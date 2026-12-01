//! Update notice: a background check at most once a day (GitHub allows 60 anonymous API calls
//! an hour per address, often shared behind a NAT), a manual check in Settings, and the
//! download/install flow per platform (see `crate::update`).

use super::GuiApp;
use super::theme::palette;
use crate::update::{self, Release};
use eframe::egui::{self, Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CHECK_INTERVAL: Duration = Duration::from_hours(24);

#[derive(Debug, Default)]
pub(super) enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// Downloaded and opened (macOS): the user finishes in Finder.
    Opened(Release),
    Failed(String),
}

#[derive(Debug)]
pub(super) enum UpdateEvent {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<PathBuf, String>),
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl GuiApp {
    /// Starts a check if the user wants automatic checks and the last one is a day old.
    pub(super) fn maybe_check_for_updates(&mut self) {
        let due = self
            .prefs
            .last_update_check
            .is_none_or(|last| now_secs().saturating_sub(last) >= CHECK_INTERVAL.as_secs());
        if self.prefs.check_for_updates && due {
            self.check_for_updates();
        }
    }

    pub(super) fn check_for_updates(&mut self) {
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading(_)
        ) {
            return;
        }
        let current = semver::Version::parse(super::VERSION)
            .expect("Cargo.toml has a valid semantic version");
        self.update = UpdateState::Checking;
        self.update_rx = Some(spawn(move || {
            UpdateEvent::Checked(update::check(&current).map_err(|err| format!("{err:#}")))
        }));
    }

    fn download_update(&mut self, release: Release) {
        let dir = std::env::temp_dir().join("claude-science-launcher-update");
        let job = release.clone();
        self.update = UpdateState::Downloading(release);
        self.update_rx = Some(spawn(move || {
            UpdateEvent::Downloaded(update::download(&job, &dir).map_err(|err| format!("{err:#}")))
        }));
    }

    /// Applies finished background work; call every frame.
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        let Some(event) = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.update_rx = None;
        match event {
            UpdateEvent::Checked(Ok(Some(release))) => {
                self.prefs.last_update_check = Some(now_secs());
                self.session.log(format!(
                    "Claude Science Launcher {} is available",
                    release.version
                ));
                self.update = UpdateState::Available(release);
            }
            UpdateEvent::Checked(Ok(None)) => {
                self.prefs.last_update_check = Some(now_secs());
                self.update = UpdateState::UpToDate;
            }
            UpdateEvent::Checked(Err(err)) | UpdateEvent::Downloaded(Err(err)) => {
                self.session.log(format!("Update failed: {err}"));
                self.update = UpdateState::Failed(err);
            }
            UpdateEvent::Downloaded(Ok(path)) => self.install(ctx, &path),
        }
    }

    fn install(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let UpdateState::Downloading(release) = std::mem::take(&mut self.update) else {
            return;
        };
        if cfg!(windows) {
            // The installer replaces the running program, so start it and quit.
            match std::process::Command::new(path).spawn() {
                Ok(_) => {
                    self.session.log("Starting the installer and quitting");
                    self.quit_application(ctx);
                }
                Err(err) => {
                    self.update = UpdateState::Failed(format!("cannot start the installer: {err}"));
                }
            }
        } else {
            match crate::desktop::open_path(path) {
                Ok(()) => self.update = UpdateState::Opened(release),
                Err(err) => self.update = UpdateState::Failed(format!("{err:#}")),
            }
        }
    }

    /// The update notice on the Overview, while there is something to say.
    pub(super) fn update_banner(&mut self, ui: &mut egui::Ui) {
        let (text, detail) = match &self.update {
            UpdateState::Available(release) => (
                format!("Claude Science Launcher {} is available.", release.version),
                if release.package.is_some() {
                    "Install downloads and verifies it, then starts the installer."
                } else {
                    "Update it the way you installed it (package manager, or `nix run` / `git pull`)."
                },
            ),
            UpdateState::Downloading(release) => (
                format!("Downloading {}…", release.version),
                "The launcher keeps working meanwhile.",
            ),
            UpdateState::Opened(release) => (
                format!("{} is open in Finder.", release.version),
                "Drag Claude Science Launcher to Applications (replace), then quit and start it again.",
            ),
            _ => return,
        };
        let release = match &self.update {
            UpdateState::Available(release) => Some(release.clone()),
            _ => None,
        };
        let color = palette(ui.ctx()).accent;
        Frame::NONE
            .fill(color.linear_multiply(0.12))
            .stroke(Stroke::new(1.0, color.linear_multiply(0.5)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(13, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(text).strong());
                        ui.label(RichText::new(detail).small().weak());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if ui.button("Later").clicked() {
                            self.update = UpdateState::Idle;
                        }
                        if let Some(release) = release {
                            if ui.button("What's new").clicked()
                                && let Err(err) = webbrowser::open(&release.page)
                            {
                                self.session
                                    .log(format!("Cannot open the release page: {err}"));
                            }
                            if release.package.is_some()
                                && ui
                                    .add(
                                        egui::Button::new(RichText::new("Install").strong())
                                            .fill(palette(ui.ctx()).accent_fill),
                                    )
                                    .clicked()
                            {
                                self.download_update(release);
                            }
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }

    /// One line for Settings › About.
    pub(super) fn update_status_text(&self) -> String {
        match &self.update {
            UpdateState::Idle => String::new(),
            UpdateState::Checking => "Checking…".to_owned(),
            UpdateState::UpToDate => "You have the latest version.".to_owned(),
            UpdateState::Available(release) => {
                format!("{} is available (see Overview).", release.version)
            }
            UpdateState::Downloading(release) => format!("Downloading {}…", release.version),
            UpdateState::Opened(release) => format!("{} is open in Finder.", release.version),
            UpdateState::Failed(err) => format!("Update check failed: {err}"),
        }
    }
}

/// Runs `job` on a thread and returns the channel its result arrives on.
fn spawn(job: impl FnOnce() -> UpdateEvent + Send + 'static) -> Receiver<UpdateEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}
