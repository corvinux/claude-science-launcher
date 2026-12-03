//! Installs Claude Science for the signed-in user when the setup does not find it, and runs
//! it as that user's own `systemd --user` service. Nothing here needs root: a server that
//! lacks a prerequisite gets a list for its administrator instead.
//!
//! Each user gets a fixed port pair derived from the account's UID ([`ports_for_uid`]), so
//! two users never collide, even while one of them has the service stopped.

use super::{SetupError, running_port};
use crate::shell_quote;
use crate::ssh;

/// Anthropic's installer: puts `claude-science` in `~/.local/bin` and checks the sandbox tools.
pub const OFFICIAL_INSTALLER: &str = "https://claude.ai/install-claude-science.sh";
/// The service the setup creates (an existing one with this name is used as it is).
const UNIT: &str = "claude-science.service";
/// How long the new service may take to report that it runs.
const START_TIMEOUT_SECS: u32 = 90;

type Session = russh::client::Handle<ssh::LauncherHandler>;

/// What the installation left running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Installed {
    pub(super) program: String,
    pub(super) data_dir: String,
    pub(super) app_port: u16,
}

/// The port pair (app, preview) for a UID: `20000 + 2 × (uid mod 20000)` and the next one.
pub(super) fn ports_for_uid(uid: u32) -> (u16, u16) {
    let app = 20_000 + 2 * (uid % 20_000);
    let app = u16::try_from(app).expect("20000 + 2 × 19999 fits in a port number");
    (app, app + 1)
}

/// Facts about the account, gathered in one round trip.
#[derive(Debug, Default, PartialEq, Eq)]
struct Facts {
    uid: Option<u32>,
    home: Option<String>,
    has_bash: bool,
    has_downloader: bool,
    has_systemctl: bool,
    has_unit: bool,
    /// A `claude-science serve` of this user runs already (maybe with another data folder).
    daemon_running: bool,
    /// Listening TCP ports, when `ss` is available.
    listening: Option<Vec<u16>>,
}

/// `home` is the physical path: when the home folder is reached through a symbolic link
/// (e.g. `/users` -> `/DATA/users`), the Claude Science sandbox cannot follow the link.
const FACTS_SCRIPT: &str = "echo uid $(id -u); \
    echo home \"$(cd \"$HOME\" 2>/dev/null && pwd -P || printf '%s' \"$HOME\")\"; \
    command -v bash >/dev/null 2>&1 && echo has bash; \
    { command -v curl || command -v wget; } >/dev/null 2>&1 && echo has downloader; \
    command -v systemctl >/dev/null 2>&1 && echo has systemctl; \
    [ -e \"$HOME/.config/systemd/user/claude-science.service\" ] && echo has unit; \
    pgrep -u \"$(id -u)\" -f '[c]laude-science serve' >/dev/null 2>&1 && echo has daemon; \
    command -v ss >/dev/null 2>&1 && echo listening $(ss -ltnH | awk '{print $4}' | sed 's/.*://'); \
    true";

fn parse_facts(stdout: &str) -> Facts {
    let mut facts = Facts::default();
    for line in stdout.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match (key, value) {
            ("uid", value) => facts.uid = value.trim().parse().ok(),
            ("home", value) if !value.is_empty() => facts.home = Some(value.to_owned()),
            ("has", "bash") => facts.has_bash = true,
            ("has", "downloader") => facts.has_downloader = true,
            ("has", "systemctl") => facts.has_systemctl = true,
            ("has", "unit") => facts.has_unit = true,
            ("has", "daemon") => facts.daemon_running = true,
            ("listening", ports) => {
                facts.listening = Some(
                    ports
                        .split_whitespace()
                        .filter_map(|port| port.parse().ok())
                        .collect(),
                );
            }
            _ => {}
        }
    }
    facts
}

/// The tools the installation cannot do without, for the administrator.
fn missing_tools(facts: &Facts) -> Vec<&'static str> {
    [
        (facts.has_bash, "bash"),
        (facts.has_downloader, "curl (or wget)"),
        (facts.has_systemctl, "systemd (systemctl)"),
    ]
    .into_iter()
    .filter_map(|(present, tool)| (!present).then_some(tool))
    .collect()
}

/// `~/…` in a remote path, resolved against the remote home.
fn resolve_home(path: &str, home: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.trim_end_matches('/')),
        None if path == "~" => home.to_owned(),
        None => path.to_owned(),
    }
}

/// A path quoted for a systemd unit's `ExecStart=`. Characters systemd would interpret
/// (specifiers, escapes, quotes) are refused rather than escaped.
fn unit_quote(path: &str) -> Result<String, SetupError> {
    if path.is_empty() || path.contains(['"', '\\', '%', '\n', '\r', '$']) {
        return Err(SetupError::UnsupportedPath {
            path: path.to_owned(),
        });
    }
    Ok(format!("\"{path}\""))
}

/// `home` is the account's physical home path; setting it keeps the sandbox from meeting a
/// home folder that is reached through a symbolic link.
fn unit_file(
    program: &str,
    data_dir: &str,
    home: &str,
    ports: (u16, u16),
) -> Result<String, SetupError> {
    Ok(format!(
        "[Unit]\n\
         Description=Claude Science (set up by Claude Science Launcher)\n\
         \n\
         [Service]\n\
         Type=simple\n\
         Environment={}\n\
         ExecStart={} serve --no-browser --data-dir {} --port {} --sandbox-port {}\n\
         Restart=always\n\
         RestartSec=5\n\
         UMask=0077\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        unit_quote(&format!("HOME={home}"))?,
        unit_quote(program)?,
        unit_quote(data_dir)?,
        ports.0,
        ports.1
    ))
}

/// `systemctl --user` needs the user's runtime directory, which a non-interactive SSH
/// session does not always export.
const USER_BUS_ENV: &str = "export XDG_RUNTIME_DIR=\"${XDG_RUNTIME_DIR:-/run/user/$(id -u)}\"; ";

/// The last lines of a command's output, for an error message.
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

async fn exec(session: &Session, script: &str) -> anyhow::Result<(String, String, bool)> {
    let (stdout, stderr, status) = ssh::remote_exec(session, script).await?;
    Ok((stdout, stderr, status == Some(0)))
}

/// Installs Claude Science if `program` is `None`, and makes sure it runs as the user's
/// service with `data_dir` (a remote path, `~/` allowed).
pub(super) async fn install_and_start(
    session: &Session,
    program: Option<&str>,
    data_dir: &str,
    installer: &str,
) -> anyhow::Result<Installed> {
    let (stdout, _, _) = exec(session, FACTS_SCRIPT).await?;
    let facts = parse_facts(&stdout);
    let missing = missing_tools(&facts);
    if !missing.is_empty() {
        return Err(SetupError::MissingTools {
            tools: missing.join(", "),
        }
        .into());
    }
    let (Some(uid), Some(home)) = (facts.uid, facts.home.clone()) else {
        return Err(SetupError::Install {
            detail: "cannot read the account's UID and home folder".to_owned(),
        }
        .into());
    };
    if facts.daemon_running && !facts.has_unit {
        // Starting a second daemon would split the user's data; let them decide.
        return Err(SetupError::OtherDaemon.into());
    }

    let program = match program {
        Some(program) => resolve_home(program, &home),
        None => install(session, installer, &home).await?,
    };
    let data_dir = resolve_home(data_dir, &home);

    let (sandbox, _, _) = exec(
        session,
        &format!("{} sandbox status 2>&1", shell_quote(&program)),
    )
    .await?;
    for line in sandbox.lines().filter(|line| !line.trim().is_empty()) {
        eprintln!("Sandbox: {line}");
    }

    if facts.has_unit {
        eprintln!("Using your existing {UNIT}");
    } else {
        let ports = ports_for_uid(uid);
        if let Some(listening) = &facts.listening
            && let Some(busy) = [ports.0, ports.1]
                .into_iter()
                .find(|port| listening.contains(port))
        {
            return Err(SetupError::PortBusy { port: busy }.into());
        }
        write_unit(session, &unit_file(&program, &data_dir, &home, ports)?).await?;
        eprintln!(
            "Created {UNIT} on ports {}/{} (from your account number)",
            ports.0, ports.1
        );
    }
    start_service(session).await?;
    let app_port = wait_until_running(session, &program, &data_dir).await?;
    eprintln!("Claude Science is running on port {app_port}");
    Ok(Installed {
        program,
        data_dir,
        app_port,
    })
}

/// Runs the official installer; returns the installed program's path.
async fn install(session: &Session, installer: &str, home: &str) -> anyhow::Result<String> {
    eprintln!("Installing Claude Science in your account with {installer} …");
    let url = shell_quote(installer);
    let script = format!(
        "set -o pipefail 2>/dev/null; if command -v curl >/dev/null 2>&1; \
         then curl -fsSL --proto '=https' {url}; else wget -qO- --https-only {url}; fi | bash 2>&1"
    );
    let (stdout, stderr, ok) = exec(session, &format!("bash -c {}", shell_quote(&script))).await?;
    for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
        eprintln!("Installer: {line}");
    }
    let program = format!("{}/.local/bin/claude-science", home.trim_end_matches('/'));
    let (version, _, present) =
        exec(session, &format!("{} --version", shell_quote(&program))).await?;
    if !ok || !present {
        return Err(SetupError::Install {
            detail: tail(&format!("{stdout}\n{stderr}"), 6),
        }
        .into());
    }
    eprintln!("Installed {}", version.trim());
    Ok(program)
}

async fn write_unit(session: &Session, unit: &str) -> anyhow::Result<()> {
    let script = format!(
        "umask 077; d=\"$HOME/.config/systemd/user\"; mkdir -p \"$d\" && \
         printf '%s' {} > \"$d/{UNIT}.tmp\" && mv \"$d/{UNIT}.tmp\" \"$d/{UNIT}\"",
        shell_quote(unit)
    );
    let (_, stderr, ok) = exec(session, &script).await?;
    if !ok {
        return Err(SetupError::Service {
            detail: tail(&stderr, 4),
        }
        .into());
    }
    Ok(())
}

/// Keeps the user's services running after logout, then enables and starts the service.
async fn start_service(session: &Session) -> anyhow::Result<()> {
    let (_, _, lingering) = exec(
        session,
        "loginctl enable-linger \"$(id -un)\" >/dev/null 2>&1 && \
         loginctl show-user \"$(id -un)\" -p Linger 2>/dev/null | grep -qx Linger=yes",
    )
    .await?;
    if !lingering {
        eprintln!(
            "Warning: Claude Science may stop when you are not signed in on the server; an \
             administrator can keep it running with: loginctl enable-linger <your user name>"
        );
    }
    // With linger just switched on, the user's service manager may still be starting.
    let script = format!(
        "{USER_BUS_ENV}i=0; until systemctl --user show-environment >/dev/null 2>&1; do \
         i=$((i+1)); [ $i -ge 10 ] && break; sleep 1; done; \
         systemctl --user daemon-reload && systemctl --user enable --now {UNIT} 2>&1"
    );
    let (stdout, stderr, ok) = exec(session, &script).await?;
    if !ok {
        return Err(SetupError::Service {
            detail: tail(&format!("{stdout}\n{stderr}"), 4),
        }
        .into());
    }
    eprintln!("Started {UNIT}");
    Ok(())
}

async fn wait_until_running(
    session: &Session,
    program: &str,
    data_dir: &str,
) -> anyhow::Result<u16> {
    let status = format!(
        "{} status --data-dir {}",
        shell_quote(program),
        shell_quote(data_dir)
    );
    let script = format!(
        "i=0; while [ $i -lt {START_TIMEOUT_SECS} ]; do s=$({status} 2>/dev/null); \
         case \"$s\" in *'\"running\":true'*|*'\"running\": true'*) echo \"$s\"; exit 0;; esac; \
         i=$((i+1)); sleep 1; done; exit 1"
    );
    let (stdout, _, _) = exec(session, &script).await?;
    // `status` prints indented JSON over several lines.
    if let Some(port) = running_port(&stdout) {
        return Ok(port);
    }
    // Stop it so a daemon that cannot start does not restart forever; running the setup
    // again enables and starts it again.
    let (journal, _, _) = exec(
        session,
        &format!(
            "{USER_BUS_ENV}journalctl --user -u {UNIT} -n 8 --no-pager -o cat 2>&1; \
             systemctl --user disable --now {UNIT} >/dev/null 2>&1"
        ),
    )
    .await?;
    Err(SetupError::NotStarted {
        detail: tail(&journal, 8),
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_follow_the_uid_and_stay_in_range() {
        assert_eq!(ports_for_uid(1000), (22_000, 22_001));
        assert_eq!(ports_for_uid(9002), (38_004, 38_005));
        assert_eq!(ports_for_uid(19_999), (59_998, 59_999));
        assert_eq!(ports_for_uid(20_000), (20_000, 20_001));
        assert_eq!(ports_for_uid(u32::MAX).1, ports_for_uid(u32::MAX).0 + 1);
    }

    #[test]
    fn facts_are_parsed_and_missing_tools_listed() {
        let facts = parse_facts(
            "uid 2005\nhome /srv/users/alice\nhas bash\nhas systemctl\nlistening 22 8100 38004\n",
        );
        assert_eq!(facts.uid, Some(2005));
        assert_eq!(facts.home.as_deref(), Some("/srv/users/alice"));
        assert_eq!(facts.listening, Some(vec![22, 8100, 38_004]));
        assert!(!facts.has_unit && !facts.daemon_running);
        assert_eq!(missing_tools(&facts), ["curl (or wget)"]);
        assert_eq!(parse_facts("uid x\n").uid, None);
    }

    #[cfg(unix)]
    #[test]
    fn the_facts_script_runs_in_sh() {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(FACTS_SCRIPT)
            .output()
            .unwrap();
        assert!(out.status.success());
        let facts = parse_facts(&String::from_utf8_lossy(&out.stdout));
        assert!(facts.uid.is_some() && facts.home.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn the_facts_script_reports_the_physical_home() {
        let dir = std::env::temp_dir().join(format!("csl-home-{}", std::process::id()));
        let real = dir.join("real");
        let link = dir.join("link");
        std::fs::create_dir_all(&real).unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(FACTS_SCRIPT)
            .env("HOME", &link)
            .output()
            .unwrap();
        let facts = parse_facts(&String::from_utf8_lossy(&out.stdout));
        let expected = real.canonicalize().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(facts.home.as_deref(), expected.to_str());
    }

    #[test]
    fn home_paths_are_resolved() {
        assert_eq!(
            resolve_home("~/.claude-science", "/home/a/"),
            "/home/a/.claude-science"
        );
        assert_eq!(resolve_home("/srv/x", "/home/a"), "/srv/x");
    }

    #[test]
    fn the_unit_quotes_paths_and_refuses_specifiers() {
        let unit = unit_file(
            "/home/a b/.local/bin/claude-science",
            "/home/a b/.claude-science",
            "/home/a b",
            (22_000, 22_001),
        )
        .unwrap();
        assert!(unit.contains("Environment=\"HOME=/home/a b\"\n"));
        assert!(unit.contains(
            "ExecStart=\"/home/a b/.local/bin/claude-science\" serve --no-browser --data-dir \
             \"/home/a b/.claude-science\" --port 22000 --sandbox-port 22001\n"
        ));
        assert!(unit.contains("WantedBy=default.target"));
        assert!(unit_file("/home/%u/cs", "/d", "/h", (1, 2)).is_err());
        assert!(unit_file("/home/a\"b", "/d", "/h", (1, 2)).is_err());
        assert!(unit_file("/p", "/d", "/home/%u", (1, 2)).is_err());
    }

    #[test]
    fn tail_keeps_the_last_non_empty_lines() {
        assert_eq!(tail("a\n\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("", 3), "");
    }
}
