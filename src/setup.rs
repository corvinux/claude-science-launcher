//! First-run setup on the server. The GUI's setup form runs it as a worker (`setup …`, the same
//! binary), so host-key trust and password prompts work exactly as when connecting.
//!
//! It verifies the server's host key, signs in (key or password), with `password-then-key`
//! creates the launcher's own SSH key and adds it to the server's `authorized_keys`, and looks
//! for Claude Science (program, data directory, running port). With `--install` it also
//! installs Claude Science in the user's account and starts it as a service when it is
//! missing or not running (see [`install`]). The result is one `CSL-SETUP {json}` line on
//! stdout; the GUI writes `config.toml` from it.

mod install;

pub use install::OFFICIAL_INSTALLER;

use crate::config::{JumpHost, expand_home, resolve_identity_file, resolve_known_hosts};
use crate::error::ErrorKind;
use crate::prompt::Prompter;
use crate::shell_quote;
use crate::ssh::{self, Identity, SshEndpoint};
use anyhow::Context;
use russh::keys::ssh_key::{LineEnding, PrivateKey, private::Ed25519Keypair};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Prefix of the report line the setup worker prints on stdout.
pub const REPORT_PREFIX: &str = "CSL-SETUP ";
/// Organisation defaults for the setup form, next to `config.toml`.
pub const DEFAULTS_FILE: &str = "setup-defaults.toml";
/// The key the setup creates for the launcher (never an existing `id_*` file).
const LAUNCHER_KEY: &str = "id_ed25519_claude_science";

/// How the user signs in during setup and afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum SignIn {
    /// An SSH key the user already has.
    #[default]
    Key,
    /// The password once, to install a new launcher key; the key from then on.
    PasswordThenKey,
    /// The password on every connection.
    Password,
}

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("cannot read {}", path.display())]
    ReadDefaults {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid TOML in {}", path.display())]
    ParseDefaults {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("cannot write the SSH key {}", path.display())]
    WriteKey {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot create the SSH key")]
    CreateKey(#[source] russh::keys::ssh_key::Error),
    #[error("cannot create a random SSH key")]
    Random(#[from] getrandom::Error),
    #[error("cannot use the existing launcher key {}", path.display())]
    LoadKey {
        path: PathBuf,
        #[source]
        source: russh::keys::Error,
    },
    #[error("could not add the key to ~/.ssh/authorized_keys on the server: {detail}")]
    InstallKey { detail: String },
    #[error(
        "the server does not accept the new key (check that it allows public-key sign-in and \
         that your home directory is not writable by others)"
    )]
    KeyNotAccepted(#[source] Box<ssh::SshError>),
    #[error("a jump server needs a key: choose \"Password, once\" or \"My SSH key\" to sign in")]
    JumpWithPassword,
    #[error("the server lacks {tools}; ask its administrator to install them")]
    MissingTools { tools: String },
    #[error("installing Claude Science failed:\n{detail}")]
    Install { detail: String },
    #[error(
        "Claude Science already runs in your account, but not with the data folder from the \
         setup form; enter that folder under Advanced (or stop it) and run the setup again"
    )]
    OtherDaemon,
    #[error(
        "port {port}, which is reserved for your account, is in use on the server; ask its \
         administrator which program uses it"
    )]
    PortBusy { port: u16 },
    #[error("the path {path} cannot be used in a systemd service (it contains % \\ \" or $)")]
    UnsupportedPath { path: String },
    #[error("could not set up the Claude Science service:\n{detail}")]
    Service { detail: String },
    #[error("Claude Science did not start; its last log lines:\n{detail}")]
    NotStarted { detail: String },
}

impl SetupError {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::ReadDefaults { .. }
            | Self::ParseDefaults { .. }
            | Self::UnsupportedPath { .. }
            | Self::JumpWithPassword => ErrorKind::Config,
            Self::WriteKey { .. } | Self::CreateKey(_) | Self::Random(_) | Self::LoadKey { .. } => {
                ErrorKind::Identity
            }
            Self::KeyNotAccepted(_) => ErrorKind::Authentication,
            Self::InstallKey { .. }
            | Self::MissingTools { .. }
            | Self::Install { .. }
            | Self::OtherDaemon
            | Self::PortBusy { .. }
            | Self::Service { .. }
            | Self::NotStarted { .. } => ErrorKind::Connection,
        }
    }
}

/// Organisation defaults for the setup form (an installer can ship them, see
/// `packaging/windows/installer.nsi`). In paths, `{user}` stands for the user name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetupDefaults {
    pub host: Option<String>,
    /// The user name on the server, for a personal build (by default the local user name).
    pub user: Option<String>,
    /// A jump server, `user@host` or `user@host:port`.
    pub jump_server: Option<String>,
    pub ssh_port: Option<u16>,
    pub sign_in: Option<SignIn>,
    pub claude_science: Option<String>,
    pub data_dir: Option<String>,
    pub remote_app_port: Option<u16>,
    pub remote_sandbox_port: Option<u16>,
    /// Preselects "install Claude Science if it is missing" in the setup form.
    pub install_claude_science: Option<bool>,
}

impl SetupDefaults {
    /// Reads the defaults next to `config_path`; `None` when there is no such file.
    pub fn load(config_path: &Path) -> Result<Option<Self>, SetupError> {
        let path = config_path.with_file_name(DEFAULTS_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(SetupError::ReadDefaults { path, source }),
        };
        toml::from_str(&text)
            .map(Some)
            .map_err(|source| SetupError::ParseDefaults { path, source })
    }
}

/// Replaces `{user}` in a path template.
pub fn expand_user(template: &str, user: &str) -> String {
    template.replace("{user}", user)
}

/// What the setup found; `None` fields were not found and keep the form's values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReport {
    /// The launcher key the setup installed (`password-then-key`).
    pub identity_file: Option<PathBuf>,
    /// The first `claude_science` candidate that is executable on the server.
    pub claude_science: Option<String>,
    /// The first `data_dir` candidate that exists on the server.
    pub data_dir: Option<String>,
    /// The port Claude Science is running on, if it runs.
    pub app_port: Option<u16>,
}

/// One setup run.
#[derive(Debug, Clone)]
pub struct SetupRequest {
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub sign_in: SignIn,
    /// For `SignIn::Key`: `None` is the usual `~/.ssh/id_*` key.
    pub identity_file: Option<PathBuf>,
    /// Candidate remote paths, first match wins (a leading `~/` is the remote home).
    pub claude_science: Vec<String>,
    pub data_dir: Vec<String>,
    /// Installer URL when Claude Science may be installed and started if it is missing or
    /// not running; `None` only looks for it.
    pub install: Option<String>,
    /// Connect through this jump server; it signs in like the target (password once, then
    /// the launcher key; or the same SSH key).
    pub jump: Option<JumpHost>,
}

/// Runs the setup and returns what it found.
pub async fn run(request: &SetupRequest, prompter: &Prompter) -> anyhow::Result<SetupReport> {
    let known_hosts = resolve_known_hosts(None)?;
    let (identity, jump_identity) = match request.sign_in {
        SignIn::Key => {
            let path = resolve_identity_file(request.identity_file.as_deref())?;
            let identity = ssh::prepare_identity(&path, prompter).await?;
            let jump_identity = match (&request.jump, &identity) {
                (None, _) => None,
                (Some(_), Identity::Key(key)) => Some(Identity::Key(key.clone())),
                // An agent connection cannot be shared; asking the agent again needs no prompt.
                (Some(_), _) => Some(ssh::prepare_identity(&path, prompter).await?),
            };
            (identity, jump_identity)
        }
        SignIn::PasswordThenKey => (
            Identity::Password,
            request.jump.as_ref().map(|_| Identity::Password),
        ),
        SignIn::Password if request.jump.is_some() => {
            return Err(SetupError::JumpWithPassword.into());
        }
        SignIn::Password => (Identity::Password, None),
    };
    let hops = Hops {
        request,
        known_hosts: &known_hosts,
        prompter,
    };
    let mut connection = hops.connect(identity, jump_identity).await?;
    eprintln!("Signed in to {}", request.host);

    let mut report = probe(&connection.session, request).await?;
    // The key goes first: should the installation below fail, running the setup again
    // still has a working key on the server.
    if request.sign_in == SignIn::PasswordThenKey {
        let path = launcher_key_path()?;
        let key = ensure_key(&path)?;
        let line = key
            .public_key()
            .to_openssh()
            .map_err(SetupError::CreateKey)?;
        install_key(&connection.session, &line).await?;
        eprintln!("Added the launcher key to ~/.ssh/authorized_keys on the server");
        if let Some(jump) = connection.jump_session() {
            install_key(jump, &line).await?;
            eprintln!("Added the launcher key to ~/.ssh/authorized_keys on the jump server");
        }
        ssh::disconnect(&connection.session).await;
        if let Some(jump) = connection.jump_session() {
            ssh::disconnect(jump).await;
        }
        // Prove the key works before the configuration starts relying on it.
        let jump_key = request
            .jump
            .as_ref()
            .map(|_| Identity::Key(Box::new(key.clone())));
        connection = hops
            .connect(Identity::Key(Box::new(key)), jump_key)
            .await
            .map_err(|err| SetupError::KeyNotAccepted(Box::new(err)))?;
        eprintln!("The launcher key works; the password is not needed any more");
        report.identity_file = Some(path);
    }
    if let Some(installer) = &request.install
        && report.app_port.is_none()
    {
        let data_dir = report
            .data_dir
            .clone()
            .or_else(|| request.data_dir.first().cloned())
            .unwrap_or_else(|| "~/.claude-science".to_owned());
        let installed = install::install_and_start(
            &connection.session,
            report.claude_science.as_deref(),
            &data_dir,
            installer,
        )
        .await;
        let installed = match installed {
            Ok(installed) => installed,
            Err(err) => {
                ssh::disconnect(&connection.session).await;
                return Err(err);
            }
        };
        report.claude_science = Some(installed.program);
        report.data_dir = Some(installed.data_dir);
        report.app_port = Some(installed.app_port);
    }
    ssh::disconnect(&connection.session).await;
    Ok(report)
}

/// How the setup reaches the server: directly, or through the request's jump server.
struct Hops<'a> {
    request: &'a SetupRequest,
    known_hosts: &'a Path,
    prompter: &'a Prompter,
}

impl Hops<'_> {
    async fn connect(
        &self,
        identity: Identity,
        jump_identity: Option<Identity>,
    ) -> Result<ssh::Connection, ssh::SshError> {
        let endpoint = |host, port, user, identity| SshEndpoint {
            host,
            port,
            user,
            known_hosts: self.known_hosts.to_owned(),
            identity,
            prompter: self.prompter.clone(),
        };
        let request = self.request;
        let target = endpoint(&request.host, request.ssh_port, &request.user, identity);
        match (&request.jump, jump_identity) {
            (Some(jump), Some(jump_identity)) => {
                let jump = endpoint(&jump.host, jump.ssh_port, &jump.user, jump_identity);
                ssh::connect_via_jump(jump, target).await
            }
            _ => ssh::connect_direct(target).await,
        }
    }
}

/// Prints the report line for the GUI.
pub fn print_report(report: &SetupReport) -> anyhow::Result<()> {
    let json = serde_json::to_string(report).context("cannot encode the setup report")?;
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{REPORT_PREFIX}{json}")?;
    stdout.flush()?;
    Ok(())
}

/// Parses a report line from the setup worker; `None` for any other line.
pub fn parse_report(line: &str) -> Option<SetupReport> {
    serde_json::from_str(line.strip_prefix(REPORT_PREFIX)?).ok()
}

/// Finds Claude Science among the candidate paths, and its port if it runs.
async fn probe(
    session: &russh::client::Handle<ssh::LauncherHandler>,
    request: &SetupRequest,
) -> anyhow::Result<SetupReport> {
    let (stdout, _, _) = ssh::remote_exec(session, &probe_script(request)).await?;
    let mut report = SetupReport::default();
    for line in stdout.lines() {
        let Some((what, index)) = line.split_once(' ') else {
            continue;
        };
        let Ok(index) = index.trim().parse::<usize>() else {
            continue;
        };
        match what {
            "claude_science" => report.claude_science = request.claude_science.get(index).cloned(),
            "data_dir" => report.data_dir = request.data_dir.get(index).cloned(),
            _ => {}
        }
    }
    match (&report.claude_science, &report.data_dir) {
        (Some(program), Some(data_dir)) => {
            let command = format!(
                "{} status --data-dir {}",
                shell_quote(program),
                shell_quote(data_dir)
            );
            if let Ok((status, _, _)) = ssh::remote_exec(session, &command).await {
                report.app_port = running_port(&status);
            }
            eprintln!("Found Claude Science at {program} (data in {data_dir})");
            match report.app_port {
                Some(port) => eprintln!("Claude Science is running on port {port}"),
                None => eprintln!("Claude Science is not running, so its port is unknown"),
            }
        }
        _ if request.install.is_some() => {
            eprintln!("Claude Science is not installed in your account yet");
        }
        _ => eprintln!(
            "Claude Science was not found at the usual places; check the paths in the setup form"
        ),
    }
    Ok(report)
}

/// A POSIX shell script that prints `claude_science <index>` and `data_dir <index>` for the
/// first candidate that exists.
fn probe_script(request: &SetupRequest) -> String {
    let find = |name: &str, test: &str, candidates: &[String]| {
        let list: Vec<String> = candidates.iter().map(|c| shell_quote(c)).collect();
        format!(
            "i=0; for c in {}; do if [ {test} \"$c\" ]; then echo {name} $i; break; fi; \
             i=$((i+1)); done",
            list.join(" ")
        )
    };
    format!(
        "{}; {}",
        find("claude_science", "-x", &request.claude_science),
        find("data_dir", "-d", &request.data_dir)
    )
}

/// The port from `claude-science status` JSON, if Claude Science is running.
fn running_port(status: &str) -> Option<u16> {
    #[derive(Deserialize)]
    struct Status {
        running: bool,
        port: Option<u16>,
    }
    let status: Status = serde_json::from_str(status).ok()?;
    status.running.then_some(status.port).flatten()
}

fn launcher_key_path() -> anyhow::Result<PathBuf> {
    Ok(expand_home(&Path::new("~/.ssh").join(LAUNCHER_KEY))?)
}

/// The launcher key at `path`: reused if an earlier setup created it, otherwise created
/// (unencrypted, readable only by the user).
fn ensure_key(path: &Path) -> Result<PrivateKey, SetupError> {
    if path.exists() {
        return russh::keys::load_secret_key(path, None).map_err(|source| SetupError::LoadKey {
            path: path.to_owned(),
            source,
        });
    }
    let mut seed = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut())?;
    let mut key = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    key.set_comment("claude-science-launcher");
    let private = key
        .to_openssh(LineEnding::LF)
        .map_err(SetupError::CreateKey)?;
    let public = key
        .public_key()
        .to_openssh()
        .map_err(SetupError::CreateKey)?;
    let write_error = |source| SetupError::WriteKey {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        create_private_dir(dir).map_err(write_error)?;
    }
    write_new_private(path, private.as_bytes()).map_err(write_error)?;
    std::fs::write(path.with_extension("pub"), format!("{public}\n")).map_err(write_error)?;
    eprintln!("Created the SSH key {}", path.display());
    Ok(key)
}

/// Adds `line` to `~/.ssh/authorized_keys` on the server unless it is there already.
async fn install_key(
    session: &russh::client::Handle<ssh::LauncherHandler>,
    line: &str,
) -> anyhow::Result<()> {
    let (_, stderr, status) = ssh::remote_exec(session, &install_script(line)).await?;
    if status != Some(0) {
        return Err(SetupError::InstallKey {
            detail: stderr.trim().to_owned(),
        }
        .into());
    }
    Ok(())
}

fn install_script(line: &str) -> String {
    let line = shell_quote(line);
    // A file without a final newline would glue the new key onto its last line.
    format!(
        "umask 077; f=\"$HOME/.ssh/authorized_keys\"; mkdir -p \"$HOME/.ssh\" && touch \"$f\" && \
         {{ grep -qxF {line} \"$f\" || {{ if [ -s \"$f\" ] && [ -n \"$(tail -c1 \"$f\")\" ]; \
         then echo >> \"$f\"; fi; printf '%s\\n' {line} >> \"$f\"; }}; }}"
    )
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    // The user profile's permissions already keep `.ssh` private on Windows.
    std::fs::create_dir_all(dir)
}

fn write_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn request() -> SetupRequest {
        SetupRequest {
            host: "lab.example".to_owned(),
            ssh_port: 22,
            user: "alice".to_owned(),
            sign_in: SignIn::PasswordThenKey,
            identity_file: None,
            claude_science: vec![
                "/srv/users/alice/.local/bin/claude-science".to_owned(),
                "~/.local/bin/claude-science".to_owned(),
            ],
            data_dir: vec!["~/.claude-science".to_owned()],
            install: None,
            jump: None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn probe_script_runs_in_sh_and_reports_indices() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("csl-probe-{}", std::process::id()));
        let bin = dir.join("bin/claude-science");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut request = request();
        request.claude_science.insert(1, bin.display().to_string());
        request.data_dir = vec![
            dir.join("missing").display().to_string(),
            dir.display().to_string(),
        ];
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(probe_script(&request))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "claude_science 1\ndata_dir 1\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn install_script_appends_once_and_keeps_lines_apart() {
        let home = std::env::temp_dir().join(format!("csl-install-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        let file = home.join(".ssh/authorized_keys");
        std::fs::write(&file, "ssh-rsa AAAA old").unwrap(); // no final newline
        let run = || {
            let status = std::process::Command::new("sh")
                .arg("-c")
                .arg(install_script("ssh-ed25519 BBBB it's new"))
                .env("HOME", &home)
                .status()
                .unwrap();
            assert!(status.success());
        };
        run();
        run();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "ssh-rsa AAAA old\nssh-ed25519 BBBB it's new\n"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn running_port_needs_a_running_daemon() {
        assert_eq!(running_port(r#"{"running":true,"port":8110}"#), Some(8110));
        assert_eq!(running_port(r#"{"running":false}"#), None);
        assert_eq!(running_port("not json"), None);
        // The real output is indented over several lines.
        assert_eq!(
            running_port("{\n  \"running\": true,\n  \"pid\": 7,\n  \"port\": 24010\n}\n"),
            Some(24010)
        );
    }

    #[test]
    fn defaults_and_reports_round_trip() {
        let defaults: SetupDefaults = toml::from_str(
            "host = \"lab.example\"\nsign_in = \"password-then-key\"\n\
             data_dir = \"/srv/users/{user}/.claude-science\"\n",
        )
        .unwrap();
        assert_eq!(defaults.sign_in, Some(SignIn::PasswordThenKey));
        assert_eq!(
            expand_user(defaults.data_dir.as_deref().unwrap(), "alice"),
            "/srv/users/alice/.claude-science"
        );
        assert!(toml::from_str::<SetupDefaults>("unknown = 1").is_err());

        let report = SetupReport {
            app_port: Some(8110),
            ..SetupReport::default()
        };
        let line = format!("{REPORT_PREFIX}{}", serde_json::to_string(&report).unwrap());
        assert_eq!(parse_report(&line), Some(report));
        assert_eq!(parse_report("other"), None);
    }

    #[test]
    fn created_keys_are_private_and_reused() {
        let dir = std::env::temp_dir().join(format!("csl-key-{}", std::process::id()));
        let path = dir.join(".ssh").join(LAUNCHER_KEY);
        let first = ensure_key(&path).unwrap();
        let second = ensure_key(&path).unwrap();
        assert_eq!(first.public_key(), second.public_key());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(path.with_extension("pub").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
