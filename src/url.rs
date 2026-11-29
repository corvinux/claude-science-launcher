//! Extracting the one-time Claude Science login URL from remote output and rewriting it to
//! the local tunnel port.

use url::Url;

/// Why the remote side did not yield a usable Claude Science URL.
#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    #[error("remote claude-science url failed (exit={code}); no diagnostic text was returned")]
    RemoteFailedSilently { code: u32 },
    #[error("remote claude-science url failed (exit={code}): {stderr}")]
    RemoteFailed { code: u32, stderr: String },
    #[error("remote output did not contain a Claude Science URL candidate")]
    NoCandidate,
    #[error(
        "remote output did not contain a usable Claude Science URL; rejected {count} URL candidate(s): {last}"
    )]
    AllRejected {
        count: usize,
        last: Box<EndpointError>,
    },
    #[error("remote Claude Science URL is not valid URL syntax")]
    InvalidSyntax(#[source] url::ParseError),
    #[error("refusing unsupported Claude Science URL scheme: {0}")]
    UnsupportedScheme(String),
    #[error("refusing unexpected remote Claude Science URL host: {0}")]
    UnexpectedHost(String),
    #[error("remote Claude Science URL points to port {found:?}, expected {expected}")]
    UnexpectedPort { found: Option<u16>, expected: u16 },
    #[error("failed to rewrite Claude Science URL to the local tunnel")]
    Rewrite,
}

pub fn extract_and_rewrite(
    raw_output: &str,
    remote_app_port: u16,
    local_app_port: u16,
) -> Result<String, EndpointError> {
    let mut rejected = 0;
    let mut last_rejection = None;
    let mut accepted = None;

    for candidate in raw_output.lines().filter_map(extract_url_candidate) {
        match validate_remote_url(&candidate, remote_app_port) {
            Ok(url) => {
                accepted = Some(url);
                break;
            }
            Err(err) => {
                rejected += 1;
                last_rejection = Some(err);
            }
        }
    }

    let mut url = accepted.ok_or_else(|| match last_rejection {
        Some(last) => EndpointError::AllRejected {
            count: rejected,
            last: Box::new(last),
        },
        None => EndpointError::NoCandidate,
    })?;
    url.set_host(Some("127.0.0.1"))
        .map_err(|_| EndpointError::Rewrite)?;
    url.set_port(Some(local_app_port))
        .map_err(|()| EndpointError::Rewrite)?;

    Ok(url.to_string())
}

fn extract_url_candidate(line: &str) -> Option<String> {
    let start = line.find("http://").or_else(|| line.find("https://"))?;
    let candidate = line[start..]
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| matches!(c, ')' | ']' | '}' | ',' | ';' | '"' | '\''));
    if candidate.is_empty() {
        None
    } else {
        Some(candidate.to_owned())
    }
}

fn validate_remote_url(candidate: &str, remote_app_port: u16) -> Result<Url, EndpointError> {
    let url = Url::parse(candidate).map_err(EndpointError::InvalidSyntax)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(EndpointError::UnsupportedScheme(url.scheme().to_owned()));
    }

    let host = url.host_str().unwrap_or_default();
    if !matches!(host, "localhost" | "127.0.0.1" | "::1") {
        return Err(EndpointError::UnexpectedHost(host.to_owned()));
    }

    let found = url.port_or_known_default();
    if found != Some(remote_app_port) {
        return Err(EndpointError::UnexpectedPort {
            found,
            expected: remote_app_port,
        });
    }

    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::{EndpointError, extract_and_rewrite};

    #[test]
    fn rewrites_localhost_url_without_touching_nonce() {
        let raw = "http://localhost:8100/?nonce=abc123\n";
        let got = extract_and_rewrite(raw, 8100, 49231).unwrap();
        assert_eq!(got, "http://127.0.0.1:49231/?nonce=abc123");
    }

    #[test]
    fn finds_url_embedded_in_cli_output() {
        let raw = "Web UI → http://localhost:8100/?nonce=abc123\n(single-use, expires in 3 min)";
        let got = extract_and_rewrite(raw, 8100, 49231).unwrap();
        assert_eq!(got, "http://127.0.0.1:49231/?nonce=abc123");
    }

    #[test]
    fn handles_url_on_stderr_style_output() {
        let raw = "warning\nhttp://localhost:8100/?nonce=abc123\nmore diagnostics";
        let got = extract_and_rewrite(raw, 8100, 49231).unwrap();
        assert_eq!(got, "http://127.0.0.1:49231/?nonce=abc123");
    }

    #[test]
    fn rejects_wrong_remote_port() {
        let raw = "http://localhost:8110/?nonce=abc123\n";
        assert!(extract_and_rewrite(raw, 8100, 49231).is_err());
    }

    #[test]
    fn rejects_non_localhost_url() {
        let raw = "https://example.com:8100/?nonce=abc123\n";
        let err = extract_and_rewrite(raw, 8100, 49231).unwrap_err();
        assert!(matches!(
            err,
            EndpointError::AllRejected { count: 1, ref last }
                if matches!(**last, EndpointError::UnexpectedHost(ref host) if host == "example.com")
        ));
    }

    #[test]
    fn reports_missing_url_candidate_clearly() {
        let err = extract_and_rewrite("no URL here", 8100, 49231).unwrap_err();
        assert!(matches!(err, EndpointError::NoCandidate));
    }
}
