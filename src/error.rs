//! User-facing error categories and how they cross the worker-process boundary.
//!
//! Modules return typed errors (`ConfigError`, `SshError`, …) that each know their
//! [`ErrorKind`]. The headless worker (`url --target …`) exits with [`ErrorKind::exit_code`];
//! the GUI maps the exit code back with [`ErrorKind::from_exit_code`] and shows
//! [`ErrorKind::notice`]. No error is ever classified by searching its message text.

use crate::config::ConfigError;
use crate::routing::RoutingError;
use crate::ssh::SshError;
use crate::url::EndpointError;
use std::fmt;
use std::process::ExitCode;

/// What kind of failure the user is looking at; decides the title and suggested action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    HostVerification,
    Identity,
    Authentication,
    LocalPort,
    Route,
    Endpoint,
    /// Anything without a more specific category (network failures, worker start-up, …).
    Connection,
}

impl ErrorKind {
    const ALL: [Self; 8] = [
        Self::Config,
        Self::HostVerification,
        Self::Identity,
        Self::Authentication,
        Self::LocalPort,
        Self::Route,
        Self::Endpoint,
        Self::Connection,
    ];

    /// First exit code of the launcher's block; kept clear of 0, 1 (generic), 2 (clap usage)
    /// and 101 (panic).
    const EXIT_CODE_BASE: u8 = 70;

    /// Classifies an error by the first typed error found in its source chain.
    pub fn of(err: &anyhow::Error) -> Self {
        err.chain()
            .find_map(|cause| {
                cause
                    .downcast_ref::<ConfigError>()
                    .map(ConfigError::kind)
                    .or_else(|| cause.downcast_ref::<SshError>().map(SshError::kind))
                    .or_else(|| {
                        cause
                            .downcast_ref::<crate::setup::SetupError>()
                            .map(crate::setup::SetupError::kind)
                    })
                    .or_else(|| cause.downcast_ref::<RoutingError>().map(|_| Self::Route))
                    .or_else(|| {
                        cause
                            .downcast_ref::<EndpointError>()
                            .map(|_| Self::Endpoint)
                    })
            })
            .unwrap_or(Self::Connection)
    }

    /// Process exit code the worker uses to report this kind to the GUI.
    pub fn exit_code(self) -> u8 {
        let index = Self::ALL
            .iter()
            .position(|kind| *kind == self)
            .expect("ALL lists every ErrorKind variant");
        Self::EXIT_CODE_BASE + u8::try_from(index).expect("fewer than 256 error kinds")
    }

    /// Inverse of [`Self::exit_code`]; `None` for codes outside the launcher's block.
    pub fn from_exit_code(code: i32) -> Option<Self> {
        let index = code.checked_sub(i32::from(Self::EXIT_CODE_BASE))?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Config => "Configuration error",
            Self::HostVerification => "SSH host verification failed",
            Self::Identity => "SSH identity unavailable",
            Self::Authentication => "SSH authentication failed",
            Self::LocalPort => "Local port unavailable",
            Self::Route => "SSH route unavailable",
            Self::Endpoint => "Claude Science endpoint unavailable",
            Self::Connection => "Connection failed",
        }
    }

    pub fn action(self) -> &'static str {
        match self {
            Self::Config => "Check the launcher configuration and restart after fixing it.",
            Self::HostVerification => "Verify the server key in your ~/.ssh/known_hosts file.",
            Self::Identity => "Check identity_file and make sure the private key is readable.",
            Self::Authentication => "Verify the SSH user, key and server-side authorization.",
            Self::LocalPort => {
                "Choose a free local port or set the local port back to 0 for automatic matching."
            }
            Self::Route => "Check the configured route and its referenced servers/CIDRs.",
            Self::Endpoint => {
                "The SSH connection may be established, but Claude Science did not provide a usable endpoint. Check the Claude Science logs."
            }
            Self::Connection => "Open Logs for the SSH/Claude Science details, then retry.",
        }
    }

    /// Builds the notice shown in the GUI; `raw` is the (already redacted) diagnostic text.
    pub fn notice(self, raw: &str) -> ErrorNotice {
        ErrorNotice {
            title: self.title().to_owned(),
            detail: compact_detail(raw),
            action: Some(self.action().to_owned()),
        }
    }
}

/// Prints `err` as a single stderr line (the GUI reads it as the notice detail) and returns
/// the exit code for its kind.
pub fn report(err: &anyhow::Error) -> ExitCode {
    eprintln!("Error: {err:#}");
    ExitCode::from(ErrorKind::of(err).exit_code())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorNotice {
    pub title: String,
    pub detail: String,
    pub action: Option<String>,
}

impl fmt::Display for ErrorNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.title, self.detail)
    }
}

fn compact_detail(raw: &str) -> String {
    let text = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join(" · ");
    let text: String = text.chars().take(480).collect();
    if text.is_empty() {
        "No diagnostic detail was returned.".to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn exit_codes_round_trip() {
        for kind in ErrorKind::ALL {
            let code = i32::from(kind.exit_code());
            assert_eq!(ErrorKind::from_exit_code(code), Some(kind));
        }
    }

    #[test]
    fn unrelated_exit_codes_are_not_kinds() {
        for code in [-1, 0, 1, 2, 69, 78, 101, 255] {
            assert_eq!(ErrorKind::from_exit_code(code), None, "code {code}");
        }
    }

    #[test]
    fn classifies_by_type_through_context_layers() {
        let err = Err::<(), _>(ConfigError::NoIdentityFile)
            .context("cannot start target")
            .unwrap_err();
        assert_eq!(ErrorKind::of(&err), ErrorKind::Identity);
    }

    #[test]
    fn untyped_errors_are_connection_errors() {
        // The text would have matched the old substring rules; the type decides now.
        let err = anyhow::anyhow!("known_hosts host key authentication failed");
        assert_eq!(ErrorKind::of(&err), ErrorKind::Connection);
    }

    #[test]
    fn keeps_error_detail_compact() {
        let notice = ErrorKind::Connection.notice("one\ntwo\nthree\nfour\nfive");
        assert!(notice.detail.contains("four"));
        assert!(!notice.detail.contains("five"));
    }
}
