//! Headless workers: `url --target …` (the connection) and `setup …` (the first-run setup),
//! spawned from the same executable; this relays their output and the user's answers.

use crate::prompt::{Answer, QUESTION_PREFIX, Question, answer_line};
use crate::setup::{REPORT_PREFIX, SetupReport, parse_report};
use crate::usage::{Usage, WORKER_LINE_PREFIX};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::Duration;

#[derive(Debug)]
pub(super) enum WorkerEvent {
    Log(String),
    UrlReady(String),
    /// Latest plan usage; `None` when Claude Science could not report it.
    Usage(Option<Usage>),
    /// The worker waits for the user (key passphrase, password, unknown host key).
    Prompt(Question),
    /// The setup worker's result.
    SetupReport(SetupReport),
    Exited(Option<i32>),
    Error(String),
}

#[derive(Debug)]
pub(super) enum WorkerCommand {
    RefreshUrl,
    RefreshUsage,
    Answer(Answer),
    Stop,
}

/// What a worker process does.
#[derive(Debug)]
pub(super) enum WorkerJob {
    /// Keep the tunnel to `target` open (`url`); its login URL is on `local_app_port`.
    Connect {
        config: std::path::PathBuf,
        target: String,
        local_app_port: u16,
    },
    /// Run the first-run setup with these `setup` arguments.
    Setup(Vec<OsString>),
}

pub(super) fn worker_process(
    exe: &Path,
    job: &WorkerJob,
    event_tx: &Sender<WorkerEvent>,
    cmd_rx: &Receiver<WorkerCommand>,
) {
    let mut command = Command::new(exe);
    let local_app_port = match job {
        WorkerJob::Connect {
            config,
            target,
            local_app_port,
        } => {
            command
                .arg("url")
                .arg("--config")
                .arg(config)
                .arg("--target")
                .arg(target);
            Some(*local_app_port)
        }
        WorkerJob::Setup(args) => {
            command.arg("setup").args(args);
            None
        }
    };
    let mut child = match command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::piped())
        .env("CLAUDE_SCIENCE_LAUNCHER_WORKER", "1")
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            let _ = event_tx.send(WorkerEvent::Error(format!(
                "Failed to start connection worker: {err}"
            )));
            return;
        }
    };

    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    if let Some(stdout) = stdout {
        let tx = event_tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(json) = line.strip_prefix(QUESTION_PREFIX) {
                    match serde_json::from_str(json) {
                        Ok(question) => {
                            let _ = tx.send(WorkerEvent::Prompt(question));
                        }
                        Err(err) => {
                            let _ = tx.send(WorkerEvent::Log(format!(
                                "Ignoring malformed prompt from the connection worker: {err}"
                            )));
                        }
                    }
                } else if let Some(json) = line.strip_prefix(WORKER_LINE_PREFIX) {
                    match serde_json::from_str(json) {
                        Ok(usage) => {
                            let _ = tx.send(WorkerEvent::Usage(usage));
                        }
                        Err(err) => {
                            let _ = tx.send(WorkerEvent::Log(format!(
                                "Ignoring malformed plan usage report: {err}"
                            )));
                        }
                    }
                } else if line.starts_with(REPORT_PREFIX) {
                    match parse_report(&line) {
                        Some(report) => {
                            let _ = tx.send(WorkerEvent::SetupReport(report));
                        }
                        None => {
                            let _ = tx.send(WorkerEvent::Log(
                                "Ignoring malformed setup report".to_owned(),
                            ));
                        }
                    }
                } else if local_app_port.is_some_and(|port| looks_like_local_url(&line, port)) {
                    let _ = tx.send(WorkerEvent::UrlReady(line));
                } else if !line.trim().is_empty() {
                    let _ = tx.send(WorkerEvent::Log(line));
                }
            }
        });
    }
    if let Some(stderr) = stderr {
        let tx = event_tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stderr)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if !line.trim().is_empty() {
                    let _ = tx.send(WorkerEvent::Log(line));
                }
            }
        });
    }

    loop {
        while let Ok(command) = cmd_rx.try_recv() {
            match command {
                WorkerCommand::RefreshUrl => send_control(stdin.as_mut(), "refresh", event_tx),
                WorkerCommand::RefreshUsage => send_control(stdin.as_mut(), "usage", event_tx),
                WorkerCommand::Answer(answer) => match answer_line(&answer) {
                    Ok(line) => send_control(stdin.as_mut(), &line, event_tx),
                    Err(err) => {
                        let _ = event_tx.send(WorkerEvent::Log(format!(
                            "Failed to encode the answer for the connection worker: {err}"
                        )));
                    }
                },
                WorkerCommand::Stop => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = event_tx.send(WorkerEvent::Exited(None));
                    return;
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = event_tx.send(WorkerEvent::Exited(status.code()));
                return;
            }
            Ok(None) => thread::sleep(Duration::from_millis(120)),
            Err(err) => {
                let _ = event_tx.send(WorkerEvent::Error(format!(
                    "Failed to monitor connection worker: {err}"
                )));
                return;
            }
        }
    }
}

/// Writes one control line (`refresh`, `usage`) to the worker's stdin.
fn send_control(pipe: Option<&mut ChildStdin>, command: &str, event_tx: &Sender<WorkerEvent>) {
    let Some(pipe) = pipe else {
        let _ = event_tx.send(WorkerEvent::Log(
            "Connection worker control pipe unavailable".to_owned(),
        ));
        return;
    };
    if let Err(err) = writeln!(pipe, "{command}").and_then(|()| pipe.flush()) {
        // Never echo the line itself: an answer can contain a passphrase.
        let _ = event_tx.send(WorkerEvent::Log(format!(
            "Failed to write to the connection worker: {err}"
        )));
    }
}

pub(super) fn looks_like_local_url(line: &str, expected_port: u16) -> bool {
    let trimmed = line.trim();
    let Ok(url) = url::Url::parse(trimmed) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
        && url.port_or_known_default() == Some(expected_port)
}

pub(super) fn browser_origin(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    Some(format!(
        "{}://{}:{}",
        url.scheme(),
        url.host_str()?,
        url.port_or_known_default()?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_loopback_url_on_expected_port() {
        assert!(looks_like_local_url(
            "http://127.0.0.1:8100/login?nonce=x",
            8100
        ));
        assert!(looks_like_local_url("  http://localhost:8100/  ", 8100));
    }

    #[test]
    fn rejects_wrong_port_remote_host_and_garbage() {
        assert!(!looks_like_local_url("http://127.0.0.1:8101/", 8100));
        assert!(!looks_like_local_url("http://203.0.113.10:8100/", 8100));
        assert!(!looks_like_local_url("ftp://127.0.0.1:8100/", 8100));
        assert!(!looks_like_local_url("Claude Science ready", 8100));
    }

    #[test]
    fn origin_drops_path_and_one_time_nonce() {
        assert_eq!(
            browser_origin("http://127.0.0.1:8100/login?nonce=secret").as_deref(),
            Some("http://127.0.0.1:8100")
        );
        assert_eq!(browser_origin("not a url"), None);
    }
}
