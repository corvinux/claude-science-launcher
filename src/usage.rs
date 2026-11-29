//! Plan usage (session and weekly limits) read from the remote Claude Science daemon.
//!
//! Claude Science has no supported interface for this yet (see `docs/anthropic-usage-request.md`).
//! This module uses the same endpoints as its web UI: a one-time login nonce from
//! `claude-science url` is exchanged at `POST /api/auth/nonce` for the `operon_auth` session
//! cookie, which then reads `GET /api/usage`. Requests travel over their own SSH direct-tcpip
//! channels, not through the local port the browser uses.
//!
//! Everything here is best-effort: a Claude Science update may change these endpoints, so a
//! failure only hides the usage card and never ends the connection.

use crate::ssh::{self, LauncherHandler};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use russh::client;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Prefix of the stdout line on which the GUI worker reports usage as JSON (`Option<Usage>`).
pub const WORKER_LINE_PREFIX: &str = "CSL-USAGE ";

const AUTH_COOKIE: &str = "operon_auth";

/// Usage failures. They are logged and hide the usage card; they never reach the worker's
/// exit code, so they are deliberately not part of `ErrorKind::of`.
#[derive(Debug, thiserror::Error)]
pub enum UsageError {
    // Boxed: `SshError` is large (Windows `io::Error` paths) and would bloat every `Result`.
    #[error(transparent)]
    Channel(Box<ssh::SshError>),
    #[error("HTTP exchange with Claude Science failed")]
    Http(#[from] hyper::Error),
    #[error("failed to build the HTTP request")]
    Request(#[from] hyper::http::Error),
    #[error("Claude Science refused the login nonce (HTTP {0})")]
    Login(StatusCode),
    #[error("Claude Science did not return a session cookie")]
    NoSessionCookie,
    #[error("the Claude Science session is no longer valid")]
    Unauthorized,
    #[error("Claude Science usage request failed (HTTP {0})")]
    Status(StatusCode),
    #[error("unexpected usage response from Claude Science")]
    Parse(#[from] serde_json::Error),
    #[error("Claude Science reported no usage data")]
    NoData,
}

impl From<ssh::SshError> for UsageError {
    fn from(err: ssh::SshError) -> Self {
        Self::Channel(Box::new(err))
    }
}

/// Plan usage as the Claude Science settings show it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub limits: Vec<Limit>,
    #[serde(default)]
    pub spend: Option<Spend>,
}

/// One rate-limit window, e.g. the current 5-hour session or the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    /// `session`, `weekly_all`, `weekly_opus`, …
    pub kind: String,
    /// `session` or `weekly`.
    #[serde(default)]
    pub group: String,
    pub percent: f64,
    /// `normal`, `warning`, … as reported by Claude Science.
    #[serde(default)]
    pub severity: String,
    /// RFC 3339 timestamp.
    #[serde(default)]
    pub resets_at: Option<String>,
    #[serde(default)]
    pub is_active: bool,
}

impl Limit {
    /// Human label for the window.
    pub fn label(&self) -> String {
        match self.kind.as_str() {
            "session" => "Current session (5 h)".to_owned(),
            "weekly_all" => "Weekly · all models".to_owned(),
            other => match other.strip_prefix("weekly_") {
                Some(model) => format!("Weekly · {model}"),
                None => other.replace('_', " "),
            },
        }
    }
}

/// Usage credits that cover requests beyond the plan limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    #[serde(default)]
    pub enabled: bool,
    pub used: Money,
    #[serde(default)]
    pub limit: Option<Money>,
    #[serde(default)]
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Money {
    pub amount_minor: i64,
    pub currency: String,
    pub exponent: u32,
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scale = 10_i64.pow(self.exponent);
        let width = self.exponent as usize;
        write!(
            f,
            "{}.{:0width$} {}",
            self.amount_minor / scale,
            (self.amount_minor % scale).abs(),
            self.currency
        )
    }
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    data: Option<Usage>,
}

/// Parses the body of `GET /api/usage`.
pub fn parse_usage(body: &[u8]) -> Result<Usage, UsageError> {
    let envelope: Envelope = serde_json::from_slice(body)?;
    envelope
        .data
        .filter(|_| envelope.ok)
        .ok_or(UsageError::NoData)
}

/// A logged-in reader of `/api/usage`. The session cookie lives only in memory.
pub struct UsageClient {
    remote_port: u16,
    cookie: Option<String>,
}

impl fmt::Debug for UsageClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UsageClient")
            .field("remote_port", &self.remote_port)
            .field("logged_in", &self.cookie.is_some())
            .finish()
    }
}

impl UsageClient {
    pub fn new(remote_port: u16) -> Self {
        Self {
            remote_port,
            cookie: None,
        }
    }

    pub fn is_logged_in(&self) -> bool {
        self.cookie.is_some()
    }

    /// Exchanges a one-time nonce from `claude-science url` for a session cookie.
    pub async fn login(
        &mut self,
        session: &client::Handle<LauncherHandler>,
        nonce: &str,
    ) -> Result<(), UsageError> {
        self.cookie = None;
        let body = serde_json::to_vec(&serde_json::json!({ "nonce": nonce }))?;
        let request = self
            .request(Method::POST, "/api/auth/nonce")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(body)))?;
        let response = send(session, self.remote_port, request).await?;
        if !response.status.is_success() {
            return Err(UsageError::Login(response.status));
        }
        self.cookie = Some(session_cookie(&response.headers).ok_or(UsageError::NoSessionCookie)?);
        Ok(())
    }

    /// Reads the current usage; [`UsageError::Unauthorized`] means "log in again".
    pub async fn fetch(
        &self,
        session: &client::Handle<LauncherHandler>,
    ) -> Result<Usage, UsageError> {
        let cookie = self.cookie.as_deref().ok_or(UsageError::Unauthorized)?;
        let request = self
            .request(Method::GET, "/api/usage")
            .header(header::COOKIE, cookie)
            .body(Full::new(Bytes::new()))?;
        let response = send(session, self.remote_port, request).await?;
        match response.status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(UsageError::Unauthorized),
            status if !status.is_success() => Err(UsageError::Status(status)),
            _ => parse_usage(&response.body),
        }
    }

    fn request(&self, method: Method, path: &str) -> hyper::http::request::Builder {
        // The daemon only serves loopback hosts; match what a local browser sends.
        Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, format!("localhost:{}", self.remote_port))
            .header(header::ACCEPT, "application/json")
    }
}

struct Response {
    status: StatusCode,
    headers: hyper::HeaderMap,
    body: Bytes,
}

async fn send(
    session: &client::Handle<LauncherHandler>,
    remote_port: u16,
    request: Request<Full<Bytes>>,
) -> Result<Response, UsageError> {
    let channel = ssh::open_forward_channel(session, remote_port).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(channel.into_stream())).await?;
    let driver = tokio::spawn(connection);
    let result = async {
        let (parts, body) = sender.send_request(request).await?.into_parts();
        let body = body.collect().await?.to_bytes();
        Ok(Response {
            status: parts.status,
            headers: parts.headers,
            body,
        })
    }
    .await;
    driver.abort();
    result
}

/// Returns `operon_auth=<value>` from the `Set-Cookie` headers, ready for a `Cookie` header.
fn session_cookie(headers: &hyper::HeaderMap) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| value.split(';').next())
        .map(str::trim)
        .find(|pair| {
            pair.split_once('=')
                .is_some_and(|(name, value)| name == AUTH_COOKIE && !value.is_empty())
        })
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from a real Claude Science 0.1.75 response; unknown keys must be ignored.
    const FIXTURE: &str = r#"{"ok":true,"data":{"five_hour":{"utilization":39},"seven_day_opus":null,
        "extra_usage":{"is_enabled":false},
        "limits":[
          {"kind":"session","group":"session","percent":39,"severity":"normal","resets_at":"2026-11-29T14:10:00.200399+00:00","scope":null,"is_active":true},
          {"kind":"weekly_all","group":"weekly","percent":7,"severity":"normal","resets_at":"2026-12-05T21:00:00.200419+00:00","scope":null,"is_active":false}],
        "spend":{"used":{"amount_minor":0,"currency":"USD","exponent":2},"limit":null,"percent":0,"severity":"normal","enabled":false,"cap":null}}}"#;

    #[test]
    fn parses_limits_and_spend() {
        let usage = parse_usage(FIXTURE.as_bytes()).unwrap();
        assert_eq!(usage.limits.len(), 2);
        assert_eq!(usage.limits[0].label(), "Current session (5 h)");
        assert!((usage.limits[0].percent - 39.0).abs() < f64::EPSILON);
        assert!(usage.limits[0].is_active);
        assert_eq!(usage.limits[1].label(), "Weekly · all models");
        let spend = usage.spend.unwrap();
        assert!(!spend.enabled);
        assert_eq!(spend.used.to_string(), "0.00 USD");
    }

    #[test]
    fn not_ok_or_missing_data_is_no_data() {
        assert!(matches!(
            parse_usage(br#"{"ok":false,"data":null}"#),
            Err(UsageError::NoData)
        ));
        assert!(matches!(
            parse_usage(br#"{"ok":true}"#),
            Err(UsageError::NoData)
        ));
    }

    #[test]
    fn worker_line_round_trips() {
        let usage = parse_usage(FIXTURE.as_bytes()).unwrap();
        let line = format!(
            "{WORKER_LINE_PREFIX}{}",
            serde_json::to_string(&Some(&usage)).unwrap()
        );
        let json = line.strip_prefix(WORKER_LINE_PREFIX).unwrap();
        assert_eq!(
            serde_json::from_str::<Option<Usage>>(json).unwrap(),
            Some(usage)
        );
        assert_eq!(serde_json::from_str::<Option<Usage>>("null").unwrap(), None);
    }

    #[test]
    fn finds_only_the_session_cookie() {
        let mut headers = hyper::HeaderMap::new();
        headers.append(
            header::SET_COOKIE,
            "operon_csrf=abc; Path=/".parse().unwrap(),
        );
        headers.append(
            header::SET_COOKIE,
            "operon_auth=s3cret; HttpOnly; SameSite=Strict; Path=/"
                .parse()
                .unwrap(),
        );
        assert_eq!(
            session_cookie(&headers).as_deref(),
            Some("operon_auth=s3cret")
        );
        headers.clear();
        headers.append(
            header::SET_COOKIE,
            "operon_auth=; Max-Age=0".parse().unwrap(),
        );
        assert_eq!(session_cookie(&headers), None);
    }

    #[test]
    fn labels_unknown_weekly_scopes() {
        let limit = Limit {
            kind: "weekly_opus".to_owned(),
            group: "weekly".to_owned(),
            percent: 1.0,
            severity: String::new(),
            resets_at: None,
            is_active: false,
        };
        assert_eq!(limit.label(), "Weekly · opus");
    }
}
