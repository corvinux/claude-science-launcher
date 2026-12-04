//! Native desktop GUI (eframe/egui).

mod layout;
mod logs;
mod overview;
mod preferences;
mod prompt;
mod session;
mod settings;
mod setup;
mod theme;
mod updates;
mod usage;
mod widgets;
mod worker;

use logs::LogView;
use session::{Effect, Session, WorkerLink};
use worker::worker_process;

use crate::browser::BrowserSession;
use crate::config::{BrowserMode, Config, ResolvedRoute, RouteType, Target};
use crate::error::ErrorKind;
use crate::routing;
use crate::tray::{TrayCommand, TrayHandle};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText};
use eframe::{App, CreationContext, egui::ViewportBuilder};
use std::path::PathBuf;
use std::sync::mpsc::{self};
use std::thread;
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_WINDOW_WIDTH: f32 = 1180.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 760.0;
const MIN_WINDOW_WIDTH: f32 = 960.0;
const MIN_WINDOW_HEIGHT: f32 = 480.0;
/// Below this width (logical points) the compact layout replaces the sidebar with a tab row:
/// a phone in portrait, about 400 points wide.
const COMPACT_WIDTH: f32 = 680.0;

/// Whether the window is narrow enough for the compact layout (see [`COMPACT_WIDTH`]).
fn is_compact(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < COMPACT_WIDTH
}
/// Plan usage limits. Claude Science links here too; its own usage panel has no URL of its own.
const USAGE_URL: &str = "https://claude.ai/settings/usage";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Overview,
    Configuration,
    Diagnostics,
    Logs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

impl ConnectionState {
    fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Ready",
            Self::Connecting => "Connecting…",
            Self::Connected => "Running",
            Self::Error => "Error",
        }
    }

    fn color(self, palette: theme::Palette) -> Color32 {
        match self {
            Self::Disconnected => palette.neutral,
            Self::Connecting => palette.warning,
            Self::Connected => palette.success,
            Self::Error => palette.critical,
        }
    }
}

pub fn run(config_path: PathBuf) -> anyhow::Result<()> {
    // Without a usable lock directory the launcher still runs, just without the guard.
    let instance = match crate::instance::default_dir().map(|dir| crate::instance::acquire(&dir)) {
        Some(Ok(crate::instance::Acquired::Secondary)) => return Ok(()),
        Some(Ok(crate::instance::Acquired::Primary(instance))) => Some(instance),
        Some(Err(err @ crate::instance::InstanceError::Signal(_))) => return Err(err.into()),
        Some(Err(err)) => {
            eprintln!(
                "Single-instance check unavailable: {:#}",
                anyhow::Error::new(err)
            );
            None
        }
        None => None,
    };
    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT])
            .with_min_inner_size([MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT])
            .with_clamp_size_to_monitor_size(true)
            .with_title("Claude Science Launcher")
            .with_app_id(crate::APP_ID),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        "Claude Science Launcher",
        native_options,
        Box::new(move |cc| Ok(Box::new(GuiApp::new(cc, config_path, instance)))),
    )
    .map_err(|err| anyhow::anyhow!("GUI failed to start: {err}"))
}

/// Android: the whole screen, OpenGL ES, and window state kept in the app's data folder.
#[cfg(target_os = "android")]
pub fn run_android(
    app: winit::platform::android::activity::AndroidApp,
    config_path: PathBuf,
    data_dir: &std::path::Path,
) -> anyhow::Result<()> {
    let native_options = eframe::NativeOptions {
        android_app: Some(app),
        persistence_path: Some(data_dir.join("gui-state.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "Claude Science Launcher",
        native_options,
        Box::new(move |cc| Ok(Box::new(GuiApp::new(cc, config_path, None)))),
    )
    .map_err(|err| anyhow::anyhow!("GUI failed to start: {err}"))
}

struct GuiApp {
    config_path: PathBuf,
    config: Config,
    config_error: Option<String>,
    selected_target: usize,
    tab: Tab,
    prefs: preferences::Preferences,
    /// Startup preferences (connect, hide to tray) still to apply on the first frame.
    startup_pending: bool,
    session: Session,
    local_ips: Vec<std::net::IpAddr>,
    show_settings: bool,
    update: updates::UpdateState,
    update_rx: Option<std::sync::mpsc::Receiver<updates::UpdateEvent>>,
    setup: setup::SetupForm,
    /// The setup form on the Config page, and whether it replaces the configuration or adds to it.
    config_form: Option<setup::ConfigForm>,
    /// Text typed into the prompt dialog (a passphrase); wiped on drop.
    prompt_input: zeroize::Zeroizing<String>,
    log_view: LogView,
    auto_scroll_logs: bool,
    log_filter: String,
    tray: Option<TrayHandle>,
    quit_requested: bool,
    hidden_to_tray: bool,
    browser: BrowserSession,
    clipboard: Option<arboard::Clipboard>,
    /// Another start of the launcher asked for the window.
    activation: mpsc::Receiver<()>,
}

impl GuiApp {
    fn new(
        cc: &CreationContext<'_>,
        config_path: PathBuf,
        instance: Option<crate::instance::Instance>,
    ) -> Self {
        let (activation_tx, activation) = mpsc::channel();
        if let Some(instance) = instance {
            let ctx = cc.egui_ctx.clone();
            // Wakes the UI the same way the tray does, which also works while it is hidden.
            instance.listen(move || {
                let _ = activation_tx.send(());
                ctx.request_repaint();
            });
        }
        let (config, config_error) = match Config::load(&config_path) {
            Ok(config) => (config, None),
            // `{:#}` on an anyhow error includes the source chain (e.g. the TOML parse error).
            Err(err) => (
                Config::default(),
                Some(format!("{:#}", anyhow::Error::new(err))),
            ),
        };
        let local_ips = routing::local_ip_addresses().unwrap_or_default();
        let prefs: preferences::Preferences = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, preferences::STORAGE_KEY))
            .unwrap_or_default();
        let browser_mode = prefs.browser_mode.unwrap_or(config.browser.mode);
        let browser_executable = config.browser.executable.clone();
        let (setup, setup_defaults_error) = setup::SetupForm::load(&config_path);
        let mut app = Self {
            config_path,
            config,
            config_error,
            selected_target: 0,
            tab: Tab::Overview,
            prefs,
            startup_pending: true,
            session: Session::default(),
            local_ips,
            show_settings: false,
            update: updates::UpdateState::Idle,
            update_rx: None,
            setup,
            config_form: None,
            prompt_input: zeroize::Zeroizing::new(String::new()),
            log_view: LogView::Launcher,
            auto_scroll_logs: true,
            log_filter: String::new(),
            tray: None,
            quit_requested: false,
            hidden_to_tray: false,
            browser: BrowserSession::new(browser_mode, browser_executable),
            clipboard: None,
            activation,
        };
        if let Some(error) = setup_defaults_error {
            app.session
                .log(format!("Ignoring the setup defaults: {error}"));
        }
        if let Some(error) = &app.config_error {
            app.session.error_notice = Some(ErrorKind::Config.notice(error));
        }
        if let Some(default) = app.config.default_target.clone()
            && let Some(idx) = app.config.targets.iter().position(|t| t.name == default)
        {
            app.selected_target = idx;
        }
        app.apply_theme(&cc.egui_ctx);
        let tray_target = app.selected_target_name();
        match crate::tray::create(&cc.egui_ctx, &tray_target) {
            Ok(tray) => {
                app.tray = Some(tray);
                app.session
                    .log("System tray integration enabled".to_owned());
            }
            Err(err) => {
                app.session.log(format!("System tray unavailable: {err}"));
            }
        }
        app.session
            .log(format!("Claude Science Launcher {VERSION}"));
        app.session
            .logs
            .push(format!("Config: {}", app.config_path.display()));
        app
    }

    /// Stops the worker and closes the managed browser when the launcher exits.
    fn shut_down(&mut self) {
        if self.session.has_worker() {
            self.session.stop_worker();
            std::thread::sleep(Duration::from_millis(150));
        }
        let _ = self.browser.close();
    }

    fn target(&self) -> Option<&Target> {
        self.config.targets.get(self.selected_target)
    }

    fn selected_target_name(&self) -> String {
        self.target()
            .map_or_else(|| "No target".to_owned(), |target| target.name.clone())
    }

    fn sync_tray(&self) {
        if let Some(tray) = self.tray.as_ref() {
            tray.update_state(
                self.session.state == ConnectionState::Connected,
                self.session.state == ConnectionState::Connecting,
                &self.selected_target_name(),
            );
        }
    }

    /// Shows queued notifications as desktop notifications, if the user wants them.
    fn show_notices(&mut self) {
        let notices = self.session.take_notices();
        if !self.prefs.notifications || notices.is_empty() {
            return;
        }
        // Sending can block briefly on D-Bus; never on the UI thread.
        thread::spawn(move || {
            for notice in notices {
                if let Err(err) = notify_rust::Notification::new()
                    .appname("Claude Science Launcher")
                    .summary(&notice.title)
                    .body(&notice.body)
                    .icon("claude-science-launcher")
                    .show()
                {
                    eprintln!("Desktop notification failed: {err}");
                }
            }
        });
    }

    /// Applies "connect on start" and "start in tray" once, on the first frame (the window
    /// must exist before it can be hidden).
    fn apply_startup_preferences(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.startup_pending) {
            return;
        }
        if self.prefs.connect_on_start && self.config_error.is_none() {
            self.start_connection();
        }
        if self.prefs.start_in_tray && self.tray.is_some() {
            self.hide_to_tray(ctx);
        }
        self.maybe_check_for_updates();
    }

    /// Loads `config.toml` again (only while disconnected) and applies the browser setting.
    pub(super) fn reload_config(&mut self) {
        if self.session.is_active() {
            return;
        }
        match Config::load(&self.config_path) {
            Ok(config) => {
                let selected = self.selected_target_name();
                self.selected_target = config
                    .targets
                    .iter()
                    .position(|target| target.name == selected)
                    .unwrap_or(0);
                self.config = config;
                self.config_error = None;
                self.session.error_notice = None;
                self.apply_browser_mode();
                self.session
                    .log(format!("Reloaded {}", self.config_path.display()));
            }
            Err(err) => {
                let error = format!("{:#}", anyhow::Error::new(err));
                self.session.error_notice = Some(ErrorKind::Config.notice(&error));
                self.session.log(format!("ERROR: {error}"));
                self.config_error = Some(error);
            }
        }
    }

    /// Rebuilds the browser session from the preference (or the config file).
    pub(super) fn apply_browser_mode(&mut self) {
        let mode = self.prefs.browser_mode.unwrap_or(self.config.browser.mode);
        if mode != self.browser.mode() {
            if let Err(err) = self.browser.close() {
                self.session.log(format!("Browser close warning: {err}"));
            }
            self.browser = BrowserSession::new(mode, self.config.browser.executable.clone());
        }
    }

    fn browser_mode_label(&self) -> &'static str {
        match self.browser.mode() {
            BrowserMode::Managed => "Managed · isolated launcher profile",
            BrowserMode::Default => "Default browser · launcher does not own it",
        }
    }

    fn route_description(&self, target: &Target) -> String {
        let Ok(server) = self.config.server_for(target) else {
            return "Invalid server".to_owned();
        };
        let Ok(route) = self.config.resolve_route(target, &self.local_ips) else {
            return "Route unavailable".to_owned();
        };
        let configured = self.config.route_for(&target.route).ok();

        match configured.map(|r| r.kind) {
            Some(RouteType::Auto) => match route {
                ResolvedRoute::Direct => "Auto · direct (local network)".to_owned(),
                ResolvedRoute::Jump { .. } => "Auto · indirect SSH route".to_owned(),
            },
            Some(RouteType::Jump) => "Indirect SSH route".to_owned(),
            Some(RouteType::Direct) => "Direct SSH".to_owned(),
            None => format!("Route · {}", server.name),
        }
    }

    fn route_short(&self, target: &Target) -> String {
        let configured = self.config.route_for(&target.route).ok();
        match configured.map(|r| r.kind) {
            Some(RouteType::Auto) => "Auto".to_owned(),
            Some(RouteType::Direct) => "Direct".to_owned(),
            Some(RouteType::Jump) => "Indirect SSH".to_owned(),
            None => "Unknown".to_owned(),
        }
    }

    fn selected_transport(&self, target: &Target) -> String {
        match self.config.resolve_route(target, &self.local_ips) {
            Ok(ResolvedRoute::Direct) => "Direct SSH".to_owned(),
            Ok(ResolvedRoute::Jump { .. }) => "SSH via configured jump route".to_owned(),
            Err(_) => "Route unavailable".to_owned(),
        }
    }

    fn start_connection(&mut self) {
        if self.session.is_active() {
            return;
        }
        let Some(target) = self.target().cloned() else {
            self.session.fail(
                ErrorKind::Config,
                "No Claude Science target is configured. Add a target to the launcher configuration.",
            );
            return;
        };

        self.session.stop_worker();
        self.session.error_notice = None;
        if let Err(err) = self.browser.close() {
            self.session.log(format!("Browser close warning: {err}"));
        }
        self.launch_worker(&target);
    }

    /// Starts a reconnect attempt when one is due (see `Session::reconnect`).
    fn reconnect_if_due(&mut self) {
        if !self.session.take_due_reconnect(std::time::Instant::now()) {
            return;
        }
        match self.target().cloned() {
            Some(target) => self.launch_worker(&target),
            None => self.session.mark_disconnected(),
        }
    }

    /// Spawns the connection worker for `target` and hands its channels to the session.
    fn launch_worker(&mut self, target: &Target) {
        let exe = match crate::worker_executable() {
            Ok(path) => path,
            Err(err) => {
                self.session.fail(
                    ErrorKind::Connection,
                    format!("Cannot locate launcher executable: {err}"),
                );
                return;
            }
        };
        let (commands, cmd_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();

        let job = worker::WorkerJob::Connect {
            config: self.config_path.clone(),
            target: target.name.clone(),
            local_app_port: local_app_port_for(target),
        };
        thread::spawn(move || {
            worker_process(&exe, &job, &event_tx, &cmd_rx);
        });

        let route_text = self.route_description(target);
        self.session
            .begin(WorkerLink { commands, events }, &target.name, route_text);
    }

    /// Opens the plan usage page in the default browser: it needs the claude.ai login, which
    /// the managed browser's per-session profile does not have.
    fn open_usage_page(&mut self) {
        if let Err(err) = webbrowser::open(USAGE_URL) {
            self.session
                .log(format!("Failed to open usage page {USAGE_URL}: {err}"));
            return;
        }
        self.session.log(format!(
            "Opened usage page {USAGE_URL} in the default browser"
        ));
        // Raising the window can take a few seconds (until the tab's title appears), so it
        // runs off the UI thread; a failure only means the user clicks the browser themselves.
        let managed_pid = self.browser.pid();
        std::thread::spawn(move || {
            if let Err(err) = crate::browser::focus_default_browser("Claude", managed_pid) {
                eprintln!("Could not focus the default browser: {err:#}");
            }
        });
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        if self.hidden_to_tray {
            return;
        }

        match crate::niri::try_hide() {
            Ok(true) => {
                self.hidden_to_tray = true;
                self.show_settings = false;
                self.session
                    .logs
                    .push("Launcher hidden to system tray (Niri)".to_owned());
            }
            Ok(false) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.hidden_to_tray = true;
                self.show_settings = false;
                self.session
                    .log("Launcher hidden to system tray".to_owned());
            }
            Err(err) => {
                self.session.log(format!("Could not hide launcher: {err}"));
            }
        }
    }

    fn show_from_tray(&mut self, ctx: &egui::Context) {
        match crate::niri::try_show() {
            Ok(true) => {
                self.hidden_to_tray = false;
                self.session
                    .logs
                    .push("Launcher restored from system tray (Niri)".to_owned());
            }
            Ok(false) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.hidden_to_tray = false;
                self.session
                    .logs
                    .push("Launcher restored from system tray".to_owned());
            }
            Err(err) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.hidden_to_tray = false;
                self.session.log(format!(
                    "Niri restore failed; revealed window directly: {err}"
                ));
            }
        }
    }

    fn poll_activation(&mut self, ctx: &egui::Context) {
        if self.activation.try_iter().count() > 0 {
            self.show_from_tray(ctx);
            self.session
                .log("Launcher already running; showing its window".to_owned());
        }
    }

    fn poll_tray_events(&mut self, ctx: &egui::Context) {
        let mut commands = Vec::new();
        if let Some(tray) = self.tray.as_ref() {
            while let Ok(command) = tray.events.try_recv() {
                commands.push(command);
            }
        }

        for command in commands {
            match command {
                TrayCommand::Show => {
                    self.show_from_tray(ctx);
                    self.session
                        .logs
                        .push("Show Launcher requested; browser state unchanged".to_owned());
                }
                TrayCommand::Connect => {
                    self.show_from_tray(ctx);
                    self.start_connection();
                }
                TrayCommand::OpenClaudeScience => {
                    self.open_claude_science(ctx, "system tray");
                }
                TrayCommand::Disconnect => {
                    self.disconnect();
                }
                TrayCommand::Settings => {
                    self.show_from_tray(ctx);
                    self.show_settings = true;
                }
                TrayCommand::About => {
                    self.show_from_tray(ctx);
                    self.session
                        .logs
                        .push(format!("Claude Science Launcher {VERSION} · Rust / eframe"));
                }
                TrayCommand::Quit => {
                    self.quit_application(ctx);
                }
            }
        }
    }

    fn open_claude_science(&mut self, ctx: &egui::Context, source: &str) {
        if self.session.local_url.is_none() {
            self.session
                .log("Claude Science is not connected".to_owned());
            return;
        }

        let target_name = self.selected_target_name();

        if self.browser.mode() == BrowserMode::Managed {
            let browser_open = match self.browser.is_open() {
                Ok(open) => open,
                Err(err) => {
                    self.session
                        .log(format!("Browser state check failed: {err}"));
                    return;
                }
            };
            if browser_open {
                match self.browser.open_current_or_focus(&target_name) {
                    Ok(()) => {
                        self.session.browser_opened = true;
                        self.session
                            .logs
                            .push(format!("Focused Claude Science from {source}"));
                        self.hide_to_tray(ctx);
                    }
                    Err(err) => self.session.log(format!(
                        "Browser launch failed; connection remains active: {err}"
                    )),
                }
                return;
            }

            if self.session.request_fresh_url() {
                self.session.log(format!(
                    "Requesting fresh Claude Science login link ({source})"
                ));
                return;
            }

            self.session.log(
                "Cannot refresh Claude Science login link: connection worker unavailable"
                    .to_owned(),
            );
            return;
        }

        match self.browser.open_current_or_focus(&target_name) {
            Ok(()) => {
                self.session.browser_opened = true;
                self.session
                    .logs
                    .push(format!("Opened Claude Science from {source}"));
                self.hide_to_tray(ctx);
            }
            Err(err) => self.session.log(format!(
                "Browser launch failed; connection remains active: {err}"
            )),
        }
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        if !self.session.has_worker() {
            return;
        }
        for event in self.session.pending_events() {
            match self.session.apply(event) {
                Some(Effect::OpenBrowser { login_url }) => self.open_login_url(ctx, &login_url),
                Some(Effect::SetupFinished(report)) => self.finish_setup(report),
                Some(Effect::CloseManagedBrowser { context }) => {
                    if self.browser.mode() == BrowserMode::Managed
                        && let Err(err) = self.browser.close()
                    {
                        self.session
                            .log(format!("Browser close warning {context}: {err}"));
                    }
                }
                None => {}
            }
        }
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    /// Opens Claude Science with the one-time login URL the worker just produced.
    fn open_login_url(&mut self, ctx: &egui::Context, login_url: &str) {
        let target_name = self.selected_target_name();
        match self.browser.open_or_focus(login_url, &target_name) {
            Ok(()) => {
                self.session.browser_opened = true;
                let browser_detail = self.browser.executable().map_or_else(
                    || self.browser_mode_label().to_owned(),
                    |path| format!("{} · {}", self.browser_mode_label(), path.display()),
                );
                self.session
                    .log(format!("Opened Claude Science ({browser_detail})"));
                self.hide_to_tray(ctx);
            }
            Err(err) => {
                self.session.browser_opened = false;
                self.session.log(format!(
                    "Browser launch failed; connection remains active: {err}"
                ));
            }
        }
    }

    pub(super) fn disconnect(&mut self) {
        self.session.stop_worker();
        if let Err(err) = self.browser.close() {
            self.session.log(format!("Browser close warning: {err}"));
        }
        self.session.mark_disconnected();
    }

    fn quit_application(&mut self, ctx: &egui::Context) {
        if self.quit_requested {
            return;
        }
        self.quit_requested = true;
        self.disconnect();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl App for GuiApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, preferences::STORAGE_KEY, &self.prefs);
    }

    #[cfg(not(target_os = "android"))]
    fn on_exit(&mut self) {
        self.shut_down();
    }

    // Android renders with glow, whose `on_exit` also gets the GL context.
    #[cfg(target_os = "android")]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shut_down();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "android")]
        crate::android::keep_running_while(self.session.is_active());
        let close_requested = ui.input(|i| i.viewport().close_requested());
        // Without a tray there is no way back to a hidden window, so closing always quits then.
        if close_requested
            && !self.quit_requested
            && self.prefs.close_to_tray
            && self.tray.is_some()
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ui.ctx());
        } else if close_requested && !self.quit_requested {
            self.quit_application(ui.ctx());
        }
        self.apply_startup_preferences(ui.ctx());
        self.apply_theme(ui.ctx());

        self.poll_tray_events(ui.ctx());
        self.poll_activation(ui.ctx());
        self.poll_events(ui.ctx());
        if self.session.state == ConnectionState::Connected
            && self.session.browser_opened
            && self.browser.mode() == BrowserMode::Managed
            && match self.browser.is_open() {
                Ok(open) => !open,
                Err(err) => {
                    self.session
                        .log(format!("Browser state check failed: {err}"));
                    false
                }
            }
        {
            self.session.browser_opened = false;
            self.session
                .logs
                .push("Managed browser closed by user; connection remains active".to_owned());
        }
        self.sync_tray();
        let ctx = ui.ctx().clone();
        self.poll_events(&ctx);
        self.reconnect_if_due();
        self.show_notices();
        self.poll_updates(&ctx);
        ctx.request_repaint_after(Duration::from_millis(250));

        self.settings_dialog(&ctx);
        self.prompt_dialog(&ctx);

        // NativeActivity draws under the Android status bar; keep the top bar clear of it.
        #[cfg(target_os = "android")]
        egui::Panel::top("android-status-bar")
            .exact_size(32.0)
            .show_separator_line(false)
            .show(ui, |_| {});
        let compact = is_compact(&ctx);
        let margin = if compact { 8 } else { 18 };
        egui::Panel::top("top").show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(margin, 8))
                .show(ui, |ui| self.top_bar(ui, compact));
        });

        if compact {
            egui::Panel::top("tabs").show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(margin, 6))
                    .show(ui, |ui| self.tab_row(ui));
            });
        } else {
            egui::Panel::left("sidebar")
                .resizable(true)
                .default_size(238.0)
                .size_range(210.0..=f32::INFINITY)
                .show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::symmetric(12, 12))
                        .show(ui, |ui| self.sidebar(ui));
                });
        }

        egui::Panel::bottom("statusbar")
            .resizable(false)
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(margin, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("●")
                                    .size(10.0)
                                    .color(self.session.state.color(theme::palette(ui.ctx()))),
                            );
                            ui.label(
                                RichText::new(self.session.state.label())
                                    .size(10.5)
                                    .strong(),
                            );
                            if let Some(target) = self.target().filter(|_| !compact) {
                                ui.separator();
                                ui.label(RichText::new(&target.server).size(10.0).weak());
                                ui.separator();
                                ui.label(RichText::new(&target.user).size(10.0).weak());
                            }
                            if let Some(url) = self.session.local_url.as_ref().filter(|_| !compact)
                            {
                                ui.separator();
                                ui.label(RichText::new(url).monospace().size(10.0).weak());
                            }
                            ui.separator();
                            ui.label(
                                RichText::new(format!(
                                    "Browser: {}",
                                    if self.session.browser_opened {
                                        "Open"
                                    } else {
                                        "Closed"
                                    }
                                ))
                                .size(10.0)
                                .weak(),
                            );
                            if !compact {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("Claude Science Launcher {VERSION}"))
                                            .size(9.5)
                                            .weak(),
                                    );
                                });
                            }
                        });
                    });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(margin, 12))
                .show(ui, |ui| {
                    if let Some(target) = self.target().cloned() {
                        self.header(ui, &target);
                        ui.add_space(12.0);
                        // Logs has its own scroll area sized to the remaining height; every
                        // other page scrolls as a whole so small screens reach its end.
                        match self.tab {
                            Tab::Overview => page_scroll(ui, |ui| self.overview(ui, &target)),
                            Tab::Configuration => {
                                page_scroll(ui, |ui| self.configuration(ui, &target));
                            }
                            Tab::Diagnostics => {
                                page_scroll(ui, |ui| self.diagnostics(ui, &target));
                            }
                            Tab::Logs => self.logs_tab(ui),
                        }
                    } else {
                        page_scroll(ui, |ui| self.no_target_view(ui));
                    }
                });
        });
    }
}

/// Shows `add_contents` in a vertical scroll area that fills the remaining page.
fn page_scroll(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt("page-scroll")
        .auto_shrink([false, false])
        .show(ui, add_contents);
}

fn local_app_port_for(target: &Target) -> u16 {
    if target.local_app_port == 0 {
        target.remote_app_port
    } else {
        target.local_app_port
    }
}

fn local_sandbox_port_for(target: &Target) -> u16 {
    if target.local_sandbox_port == 0 {
        target.remote_sandbox_port
    } else {
        target.local_sandbox_port
    }
}
