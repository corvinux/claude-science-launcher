//! Connection session state, kept free of egui so it can be unit-tested.
//!
//! [`Session`] owns the connection lifecycle: the worker channels, the connection state, the
//! status texts and the (redacted) log. It never touches the browser or the window; instead
//! [`Session::apply`] returns an [`Effect`] that `GuiApp` carries out.

use super::ConnectionState;
use super::logs::redact_sensitive_log;
use super::worker::{WorkerCommand, WorkerEvent, browser_origin};
use crate::error::{ErrorKind, ErrorNotice};
use crate::prompt::{Answer, Question};
use crate::setup::SetupReport;
use crate::usage::Usage;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Fallback browser origin when the worker's URL cannot be parsed.
const FALLBACK_ORIGIN: &str = "http://localhost:8100";

/// Channels to the running connection worker thread.
#[derive(Debug)]
pub(super) struct WorkerLink {
    pub(super) commands: Sender<WorkerCommand>,
    pub(super) events: Receiver<WorkerEvent>,
}

/// Side effect requested by a worker event, carried out by the GUI.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    /// Open (or focus) Claude Science with this one-time login URL.
    OpenBrowser { login_url: String },
    /// Close a managed browser; `context` completes the "Browser close warning …" log line.
    CloseManagedBrowser { context: &'static str },
    /// The setup worker finished: write the configuration from its report and connect.
    SetupFinished(SetupReport),
}

/// Delay before reconnect attempt `n` (1-based): quick at first, then at most once a minute.
fn reconnect_delay(attempt: u32) -> Duration {
    const DELAYS: [u64; 6] = [2, 5, 10, 20, 30, 60];
    let index = usize::try_from(attempt.saturating_sub(1)).unwrap_or(usize::MAX);
    Duration::from_secs(DELAYS.get(index).copied().unwrap_or(60))
}

/// Automatic reconnection after a lost connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Reconnect {
    /// 1-based number of the next (or running) attempt.
    pub(super) attempt: u32,
    /// When the next attempt starts; `None` while an attempt is running.
    pub(super) due: Option<Instant>,
}

/// A desktop notification the GUI should show (if the user wants notifications).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Notice {
    pub(super) title: String,
    pub(super) body: String,
}

/// Usage levels that trigger a notification, highest first.
const USAGE_ALERTS: [u8; 2] = [95, 80];

/// Plan usage and when the GUI received it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct UsageSnapshot {
    pub(super) usage: Usage,
    pub(super) received: Instant,
}

#[derive(Debug)]
pub(super) struct Session {
    pub(super) state: ConnectionState,
    pub(super) route_text: String,
    pub(super) status_detail: String,
    pub(super) error_notice: Option<ErrorNotice>,
    pub(super) logs: Vec<String>,
    pub(super) browser_opened: bool,
    /// Browser origin of the running app (never the one-time login URL).
    pub(super) local_url: Option<String>,
    pub(super) connected_since: Option<Instant>,
    /// Latest plan usage; `None` while unknown or unavailable.
    pub(super) usage: Option<UsageSnapshot>,
    /// A question the worker is waiting on (key passphrase, unknown host key).
    pub(super) pending_prompt: Option<Question>,
    /// Set while the launcher reconnects on its own after the connection was lost.
    pub(super) reconnect: Option<Reconnect>,
    /// Passphrases and passwords given during this connection, by [`Question::secret_id`], so
    /// that reconnecting (or connecting right after setup) does not ask again. Memory only;
    /// forgotten on disconnect or on an error that ends reconnecting.
    secrets: HashMap<String, Zeroizing<String>>,
    /// The setup run just finished: the connection that follows may reuse its secrets once.
    after_setup: bool,
    /// The running worker is the first-run setup, not a connection.
    in_setup: bool,
    /// The setup worker's result, until it exits.
    setup_report: Option<SetupReport>,
    /// Highest usage alert already sent per limit kind; reset when usage drops below 80 %.
    usage_alerted: HashMap<String, u8>,
    /// Notifications waiting for the GUI.
    notices: Vec<Notice>,
    worker: Option<WorkerLink>,
    /// Last `Error: …` line the worker printed (already redacted); detail for a failed exit.
    last_worker_error: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            route_text: "Not connected".to_owned(),
            status_detail: "Ready to connect".to_owned(),
            error_notice: None,
            logs: Vec::new(),
            browser_opened: false,
            local_url: None,
            connected_since: None,
            usage: None,
            pending_prompt: None,
            reconnect: None,
            secrets: HashMap::new(),
            after_setup: false,
            in_setup: false,
            setup_report: None,
            usage_alerted: HashMap::new(),
            notices: Vec::new(),
            worker: None,
            last_worker_error: None,
        }
    }
}

impl Session {
    pub(super) fn log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
    }

    pub(super) fn is_active(&self) -> bool {
        matches!(
            self.state,
            ConnectionState::Connected | ConnectionState::Connecting
        )
    }

    pub(super) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }

    /// Records that a worker was started for `target_name` over `route_text`.
    pub(super) fn begin(&mut self, worker: WorkerLink, target_name: &str, route_text: String) {
        self.worker = Some(worker);
        self.last_worker_error = None;
        self.state = ConnectionState::Connecting;
        self.error_notice = None;
        if let Some(reconnect) = self.reconnect {
            // Reconnecting keeps the open browser and its tab.
            self.status_detail = format!("Reconnecting (attempt {})…", reconnect.attempt);
        } else {
            "Establishing secure connection…".clone_into(&mut self.status_detail);
            self.browser_opened = false;
        }
        self.local_url = None;
        self.connected_since = None;
        self.usage = None;
        self.pending_prompt = None;
        self.log(format!("Target: {target_name}"));
        self.log(format!("Route: {route_text}"));
        self.route_text = route_text;
    }

    /// Records that the setup worker was started for `account`.
    pub(super) fn begin_setup(&mut self, worker: WorkerLink, account: &str) {
        self.begin(worker, account, "Setup".to_owned());
        self.in_setup = true;
        self.setup_report = None;
        "Signing in and checking the server…".clone_into(&mut self.status_detail);
    }

    /// Starts the due reconnect attempt: returns `true` if the GUI should launch a worker now.
    pub(super) fn take_due_reconnect(&mut self, now: Instant) -> bool {
        match &mut self.reconnect {
            Some(reconnect) if reconnect.due.is_some_and(|due| due <= now) => {
                reconnect.due = None;
                true
            }
            _ => false,
        }
    }

    /// Makes a scheduled reconnect attempt start now.
    pub(super) fn reconnect_now(&mut self) {
        if let Some(reconnect) = &mut self.reconnect
            && reconnect.due.is_some()
        {
            reconnect.due = Some(Instant::now());
        }
    }

    /// Takes the notifications produced since the last call.
    pub(super) fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    fn notify(&mut self, title: &str, body: impl Into<String>) {
        self.notices.push(Notice {
            title: title.to_owned(),
            body: body.into(),
        });
    }

    /// Queues a notification the first time a limit passes 80 % and 95 % in its window.
    fn check_usage_alerts(&mut self, usage: &crate::usage::Usage) {
        for limit in &usage.limits {
            let alerted = self.usage_alerted.entry(limit.kind.clone()).or_insert(0);
            if limit.percent < f64::from(USAGE_ALERTS[1]) {
                *alerted = 0; // a new window started
                continue;
            }
            let Some(level) = USAGE_ALERTS
                .into_iter()
                .find(|level| limit.percent >= f64::from(*level) && *alerted < *level)
            else {
                continue;
            };
            *alerted = level;
            let body = format!("{} is at {:.0} %.", limit.label(), limit.percent);
            self.notify("Claude plan usage", body);
        }
    }

    fn schedule_reconnect(&mut self, attempt: u32, reason: &str) {
        let delay = reconnect_delay(attempt);
        self.state = ConnectionState::Connecting;
        self.error_notice = None;
        self.status_detail = format!("{reason} · reconnecting");
        self.log(format!(
            "{reason}; reconnect attempt {attempt} in {} s",
            delay.as_secs()
        ));
        self.reconnect = Some(Reconnect {
            attempt,
            due: Some(Instant::now() + delay),
        });
    }

    /// Asks the worker to stop and forgets its channels.
    pub(super) fn stop_worker(&mut self) {
        if let Some(worker) = self.worker.take() {
            // The worker may already have exited; nothing to do if it is gone.
            let _ = worker.commands.send(WorkerCommand::Stop);
        }
        self.connected_since = None;
        self.usage = None;
        self.pending_prompt = None;
        self.reconnect = None;
        // Right after setup the connection being started may still need the setup's password.
        if !self.after_setup {
            self.secrets.clear();
        }
    }

    /// Sends the user's answer to the pending question and clears it.
    pub(super) fn answer(&mut self, answer: Answer) {
        if let (
            Some(id),
            Answer::Secret {
                secret: Some(given),
            },
        ) = (
            self.pending_prompt.take().and_then(|q| q.secret_id()),
            &answer,
        ) {
            self.secrets.insert(id, Zeroizing::new(given.clone()));
        }
        if let Some(worker) = &self.worker {
            let _ = worker.commands.send(WorkerCommand::Answer(answer));
        }
    }

    /// Asks the worker to read plan usage now. Returns `false` if no worker is running.
    pub(super) fn request_usage(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.commands.send(WorkerCommand::RefreshUsage).is_ok())
    }

    /// Asks the worker for a fresh one-time login URL. Returns `false` if no worker is running.
    pub(super) fn request_fresh_url(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.commands.send(WorkerCommand::RefreshUrl).is_ok())
    }

    /// Moves to the error state with a `kind` notice; `raw` is the diagnostic detail.
    pub(super) fn fail(&mut self, kind: ErrorKind, raw: impl Into<String>) {
        let raw = raw.into();
        let notice = kind.notice(&raw);
        self.state = ConnectionState::Error;
        self.status_detail.clone_from(&notice.title);
        self.error_notice = Some(notice);
        self.log(format!("ERROR: {raw}"));
        self.clear_connection();
    }

    /// Resets to the idle state after the user disconnected.
    pub(super) fn mark_disconnected(&mut self) {
        self.after_setup = false;
        self.stop_worker();
        self.state = ConnectionState::Disconnected;
        self.error_notice = None;
        "Ready to connect".clone_into(&mut self.status_detail);
        "Not connected".clone_into(&mut self.route_text);
        self.browser_opened = false;
        self.local_url = None;
        self.log("Disconnected");
    }

    /// Drains all pending worker events without blocking.
    pub(super) fn pending_events(&self) -> Vec<WorkerEvent> {
        self.worker
            .as_ref()
            .map(|worker| worker.events.try_iter().collect())
            .unwrap_or_default()
    }

    /// Applies one worker event and returns the side effect the GUI must perform, if any.
    pub(super) fn apply(&mut self, event: WorkerEvent) -> Option<Effect> {
        match event {
            WorkerEvent::Log(line) => {
                let safe = redact_sensitive_log(&line);
                if let Some(detail) = safe.strip_prefix("Error: ") {
                    self.last_worker_error = Some(detail.to_owned());
                }
                if !safe.trim().is_empty() {
                    self.log(safe);
                }
                None
            }
            WorkerEvent::UrlReady(login_url) => {
                self.after_setup = false;
                let reconnected = self.reconnect.take().is_some();
                self.state = ConnectionState::Connected;
                "Tunnel active · Claude Science ready".clone_into(&mut self.status_detail);
                self.connected_since = Some(Instant::now());
                self.local_url =
                    Some(browser_origin(&login_url).unwrap_or_else(|| FALLBACK_ORIGIN.to_owned()));
                if reconnected {
                    self.log("Reconnected");
                    self.notify("Claude Science", "Reconnected.");
                }
                // After a reconnect the open browser keeps its tab; it reconnects by itself.
                (!(reconnected && self.browser_opened)).then_some(Effect::OpenBrowser { login_url })
            }
            WorkerEvent::Prompt(question) => {
                // While reconnecting (or right after setup), answer with a secret the user
                // already gave. (A wrong remembered one cannot loop: the worker gives up after
                // three tries.)
                if (self.reconnect.is_some() || self.after_setup)
                    && let Some(id) = question.secret_id()
                    && let Some(known) = self.secrets.get(&id)
                {
                    let answer = Answer::Secret {
                        secret: Some(known.as_str().to_owned()),
                    };
                    if let Some(worker) = &self.worker {
                        let _ = worker.commands.send(WorkerCommand::Answer(answer));
                    }
                    return None;
                }
                self.log(match &question {
                    Question::Passphrase { .. } => "Waiting for the SSH key passphrase",
                    Question::Password { .. } => "Waiting for the password",
                    Question::TrustHost { .. } => "Waiting for confirmation of an unknown host key",
                });
                self.pending_prompt = Some(question);
                None
            }
            WorkerEvent::SetupReport(report) => {
                self.setup_report = Some(report);
                None
            }
            WorkerEvent::Usage(usage) => {
                if let Some(usage) = &usage {
                    self.check_usage_alerts(usage);
                }
                self.usage = usage.map(|usage| UsageSnapshot {
                    usage,
                    received: Instant::now(),
                });
                None
            }
            WorkerEvent::Exited(code) if self.in_setup => {
                self.in_setup = false;
                match (code, self.setup_report.take()) {
                    (Some(0), Some(report)) => {
                        // Keep the secrets: the connection that follows may need the password.
                        self.worker = None;
                        self.pending_prompt = None;
                        self.after_setup = true;
                        self.state = ConnectionState::Disconnected;
                        "Setup finished".clone_into(&mut self.status_detail);
                        self.log("Setup finished");
                        Some(Effect::SetupFinished(report))
                    }
                    (code, _) => {
                        self.on_worker_exit(code.filter(|code| *code != 0).or(Some(1)));
                        None
                    }
                }
            }
            WorkerEvent::Exited(code) => {
                if self.should_reconnect(code) {
                    let attempt = self.reconnect.map_or(1, |reconnect| reconnect.attempt + 1);
                    let reason = if attempt == 1 {
                        "Connection lost"
                    } else {
                        "Reconnect failed"
                    };
                    self.worker = None;
                    self.connected_since = None;
                    self.usage = None;
                    if attempt == 1 {
                        self.notify("Claude Science", "Connection lost. Reconnecting…");
                    }
                    self.schedule_reconnect(attempt, reason);
                    return None;
                }
                self.reconnect = None;
                self.on_worker_exit(code);
                Some(Effect::CloseManagedBrowser {
                    context: "after worker exit",
                })
            }
            WorkerEvent::Error(err) => {
                self.fail(ErrorKind::Connection, err);
                Some(Effect::CloseManagedBrowser {
                    context: "after connection error",
                })
            }
        }
    }

    /// Whether a worker exit is a lost connection worth retrying, rather than a deliberate stop
    /// (`None`: the GUI killed it) or a problem that retrying cannot fix (wrong key, untrusted
    /// host, bad configuration).
    fn should_reconnect(&self, code: Option<i32>) -> bool {
        let Some(code) = code else {
            return false;
        };
        match (self.state, self.reconnect) {
            (ConnectionState::Connected, _) => true,
            (ConnectionState::Connecting, Some(_)) => matches!(
                ErrorKind::from_exit_code(code),
                None | Some(ErrorKind::Connection | ErrorKind::Endpoint | ErrorKind::LocalPort)
            ),
            _ => false,
        }
    }

    fn on_worker_exit(&mut self, code: Option<i32>) {
        match (self.state, code) {
            (ConnectionState::Connecting, Some(0)) | (ConnectionState::Connected, _) => {
                self.state = ConnectionState::Disconnected;
                self.error_notice = None;
                self.status_detail = match code {
                    Some(0) => "Connection closed".to_owned(),
                    Some(code) => format!("Connection worker exited with code {code}"),
                    None => "Connection worker stopped".to_owned(),
                };
                self.log("Tunnel stopped");
            }
            (ConnectionState::Connecting, Some(code)) => {
                let kind = ErrorKind::from_exit_code(code).unwrap_or(ErrorKind::Connection);
                let detail = self.last_worker_error.take().unwrap_or_else(|| {
                    format!("Connection worker exited with code {code}. Check the SSH/Claude Science logs for the underlying error.")
                });
                self.fail(kind, detail);
            }
            (ConnectionState::Connecting, None) => self.fail(
                ErrorKind::Connection,
                "Connection worker stopped before the connection was established. Check the SSH/Claude Science logs for details.",
            ),
            (ConnectionState::Disconnected | ConnectionState::Error, _) => {}
        }
        self.clear_connection();
    }

    fn clear_connection(&mut self) {
        self.secrets.clear();
        self.after_setup = false;
        self.browser_opened = false;
        self.local_url = None;
        self.worker = None;
        self.connected_since = None;
        self.usage = None;
        self.pending_prompt = None;
        self.reconnect = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn connecting() -> (Session, Receiver<WorkerCommand>) {
        let (commands, command_rx) = mpsc::channel();
        let (_event_tx, events) = mpsc::channel();
        let mut session = Session::default();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        (session, command_rx)
    }

    #[test]
    fn url_ready_connects_and_keeps_only_the_origin() {
        let (mut session, _rx) = connecting();
        let effect = session.apply(WorkerEvent::UrlReady(
            "http://127.0.0.1:8100/login?nonce=secret".to_owned(),
        ));
        assert_eq!(session.state, ConnectionState::Connected);
        assert_eq!(session.local_url.as_deref(), Some("http://127.0.0.1:8100"));
        assert!(session.connected_since.is_some());
        assert_eq!(
            effect,
            Some(Effect::OpenBrowser {
                login_url: "http://127.0.0.1:8100/login?nonce=secret".to_owned()
            })
        );
    }

    fn connected() -> (Session, Receiver<WorkerCommand>) {
        let (mut session, rx) = connecting();
        session.apply(WorkerEvent::UrlReady(
            "http://127.0.0.1:8100/?nonce=x".to_owned(),
        ));
        session.browser_opened = true;
        (session, rx)
    }

    #[test]
    fn lost_connection_reconnects_without_closing_the_browser() {
        let (mut session, _rx) = connected();
        // The remote side closed the session: the worker exits on its own.
        assert_eq!(session.apply(WorkerEvent::Exited(Some(0))), None);
        assert_eq!(session.state, ConnectionState::Connecting);
        let reconnect = session.reconnect.expect("reconnect scheduled");
        assert_eq!(reconnect.attempt, 1);
        assert!(!session.take_due_reconnect(Instant::now()));
        session.reconnect_now();
        assert!(session.take_due_reconnect(Instant::now()));

        // The attempt fails on the network: try again, later.
        let (commands, _rx2) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        let network = i32::from(ErrorKind::Connection.exit_code());
        assert_eq!(session.apply(WorkerEvent::Exited(Some(network))), None);
        assert_eq!(session.reconnect.map(|r| r.attempt), Some(2));

        // It succeeds: no new browser window, the existing tab stays.
        session.reconnect_now();
        assert!(session.take_due_reconnect(Instant::now()));
        let (commands, _rx3) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        let effect = session.apply(WorkerEvent::UrlReady(
            "http://127.0.0.1:8100/?nonce=y".to_owned(),
        ));
        assert_eq!(effect, None);
        assert_eq!(session.state, ConnectionState::Connected);
        assert!(session.reconnect.is_none());
    }

    #[test]
    fn reconnect_stops_on_errors_retrying_cannot_fix() {
        let (mut session, _rx) = connected();
        session.apply(WorkerEvent::Exited(Some(255)));
        session.reconnect_now();
        assert!(session.take_due_reconnect(Instant::now()));
        let (commands, _rx2) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        let auth = i32::from(ErrorKind::Authentication.exit_code());
        let effect = session.apply(WorkerEvent::Exited(Some(auth)));
        assert!(matches!(effect, Some(Effect::CloseManagedBrowser { .. })));
        assert_eq!(session.state, ConnectionState::Error);
        assert!(session.reconnect.is_none());
    }

    #[test]
    fn user_stop_and_disconnect_never_reconnect() {
        let (mut session, _rx) = connected();
        session.apply(WorkerEvent::Exited(None));
        assert!(session.reconnect.is_none());
        let (mut session, _rx) = connected();
        session.apply(WorkerEvent::Exited(Some(0)));
        session.mark_disconnected();
        assert!(session.reconnect.is_none());
    }

    #[test]
    fn reconnect_reuses_the_passphrase_but_disconnect_forgets_it() {
        let key = "/home/u/.ssh/id_ed25519".to_owned();
        let (mut session, command_rx) = connecting();
        session.apply(WorkerEvent::Prompt(Question::Passphrase {
            key: key.clone(),
        }));
        session.answer(Answer::Secret {
            secret: Some("pw".to_owned()),
        });
        let _ = command_rx.try_recv();
        session.apply(WorkerEvent::UrlReady(
            "http://127.0.0.1:8100/?nonce=x".to_owned(),
        ));
        session.apply(WorkerEvent::Exited(Some(0)));
        session.reconnect_now();
        assert!(session.take_due_reconnect(Instant::now()));

        let (commands, command_rx) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        session.apply(WorkerEvent::Prompt(Question::Passphrase {
            key: key.clone(),
        }));
        assert!(session.pending_prompt.is_none(), "answered without asking");
        assert!(matches!(
            command_rx.try_recv(),
            Ok(WorkerCommand::Answer(Answer::Secret { secret: Some(p) })) if p == "pw"
        ));

        session.mark_disconnected();
        let (commands, _rx) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        session.apply(WorkerEvent::Prompt(Question::Passphrase { key }));
        assert!(
            session.pending_prompt.is_some(),
            "asked again after disconnect"
        );
    }

    #[test]
    fn usage_alerts_fire_once_per_level_and_window() {
        use crate::usage::{Limit, Usage};
        let usage = |percent| {
            Some(Usage {
                limits: vec![Limit {
                    kind: "session".to_owned(),
                    group: "session".to_owned(),
                    percent,
                    severity: String::new(),
                    resets_at: None,
                    is_active: true,
                }],
                spend: None,
            })
        };
        let (mut session, _rx) = connected();
        let _ = session.take_notices();
        for (percent, alerts) in [
            (50.0, 0),
            (81.0, 1),
            (85.0, 0),
            (96.0, 1),
            (99.0, 0),
            (10.0, 0),
            (82.0, 1),
        ] {
            session.apply(WorkerEvent::Usage(usage(percent)));
            assert_eq!(session.take_notices().len(), alerts, "at {percent} %");
        }
    }

    #[test]
    fn connection_loss_and_recovery_are_notified_once() {
        let (mut session, _rx) = connected();
        let _ = session.take_notices();
        session.apply(WorkerEvent::Exited(Some(0)));
        assert_eq!(session.take_notices().len(), 1);
        session.reconnect_now();
        assert!(session.take_due_reconnect(Instant::now()));
        let (commands, _rx2) = mpsc::channel();
        let (_tx, events) = mpsc::channel();
        session.begin(
            WorkerLink { commands, events },
            "lab/alice",
            "Direct".to_owned(),
        );
        session.apply(WorkerEvent::Exited(Some(i32::from(
            ErrorKind::Connection.exit_code(),
        ))));
        assert!(
            session.take_notices().is_empty(),
            "no repeat for later attempts"
        );
    }

    #[test]
    fn reconnect_backs_off_to_a_minute() {
        assert_eq!(reconnect_delay(1), Duration::from_secs(2));
        assert_eq!(reconnect_delay(3), Duration::from_secs(10));
        assert_eq!(reconnect_delay(50), Duration::from_mins(1));
    }

    #[test]
    fn prompt_is_answered_once_and_cleared_on_disconnect() {
        let (mut session, command_rx) = connecting();
        let question = Question::Passphrase {
            key: "/home/u/.ssh/id_ed25519".to_owned(),
        };
        session.apply(WorkerEvent::Prompt(question.clone()));
        assert_eq!(session.pending_prompt, Some(question.clone()));
        session.answer(Answer::Secret { secret: None });
        assert!(session.pending_prompt.is_none());
        assert!(matches!(
            command_rx.try_recv(),
            Ok(WorkerCommand::Answer(Answer::Secret { secret: None }))
        ));
        session.apply(WorkerEvent::Prompt(question));
        session.mark_disconnected();
        assert!(session.pending_prompt.is_none());
    }

    #[test]
    fn usage_is_kept_until_unavailable_or_disconnect() {
        let (mut session, command_rx) = connecting();
        let usage = crate::usage::Usage::default();
        assert_eq!(session.apply(WorkerEvent::Usage(Some(usage.clone()))), None);
        assert_eq!(session.usage.as_ref().map(|s| &s.usage), Some(&usage));
        assert!(session.request_usage());
        assert!(matches!(
            command_rx.try_recv(),
            Ok(WorkerCommand::RefreshUsage)
        ));
        session.apply(WorkerEvent::Usage(None));
        assert!(session.usage.is_none());
        session.apply(WorkerEvent::Usage(Some(usage)));
        session.mark_disconnected();
        assert!(session.usage.is_none());
    }

    #[test]
    fn failed_exit_while_connecting_is_an_error() {
        let (mut session, _rx) = connecting();
        session.apply(WorkerEvent::Exited(Some(255)));
        assert_eq!(session.state, ConnectionState::Error);
        assert!(session.error_notice.is_some());
        assert!(!session.has_worker());
    }

    #[test]
    fn worker_exit_code_selects_the_notice_and_error_line_is_the_detail() {
        let (mut session, _rx) = connecting();
        session.apply(WorkerEvent::Log(
            "Error: SSH connection to jump server failed: Unknown server key".to_owned(),
        ));
        let code = ErrorKind::HostVerification.exit_code();
        session.apply(WorkerEvent::Exited(Some(i32::from(code))));
        let notice = session.error_notice.expect("failed exit produces a notice");
        assert_eq!(notice.title, ErrorKind::HostVerification.title());
        assert!(notice.detail.contains("jump server failed"));
    }

    #[test]
    fn stopped_worker_after_connect_is_a_clean_disconnect() {
        // `None`: the GUI stopped the worker (a lost connection exits with a code instead and
        // reconnects, see `lost_connection_reconnects_without_closing_the_browser`).
        let (mut session, _rx) = connecting();
        session.apply(WorkerEvent::UrlReady("http://127.0.0.1:8100/".to_owned()));
        session.apply(WorkerEvent::Exited(None));
        assert_eq!(session.state, ConnectionState::Disconnected);
        assert_eq!(session.status_detail, "Connection worker stopped");
        assert_eq!(session.local_url, None);
    }

    #[test]
    fn worker_logs_are_redacted() {
        let (mut session, _rx) = connecting();
        session.apply(WorkerEvent::Log(
            "Connecting to alice@host:22 via root@10.0.0.1:22 ...".to_owned(),
        ));
        let last = session.logs.last().expect("a log line was recorded");
        assert!(!last.contains("10.0.0.1"));
    }

    #[test]
    fn disconnect_stops_the_worker() {
        let (mut session, command_rx) = connecting();
        session.mark_disconnected();
        assert!(matches!(command_rx.try_recv(), Ok(WorkerCommand::Stop)));
        assert_eq!(session.state, ConnectionState::Disconnected);
        assert!(!session.request_fresh_url());
    }
}
