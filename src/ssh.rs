//! SSH transport: host-key verification, authentication, jump hosts and port forwarding.

use crate::error::ErrorKind;
use crate::prompt::Prompter;
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{
    self, HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
    known_hosts::{check_known_hosts_path, learn_known_hosts_path},
};
use russh::{ChannelMsg, Disconnect, client};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

/// SSH failures. Messages about the jump hop deliberately omit its host name, because they
/// are shown in the GUI (see the privacy boundary in DESIGN.md).
#[derive(Debug, thiserror::Error)]
pub enum SshError {
    #[error("SSH host is empty")]
    EmptyHost,
    #[error("SSH port must be non-zero")]
    ZeroPort,
    #[error("failed to load SSH identity {}", path.display())]
    LoadKey {
        path: PathBuf,
        #[source]
        source: keys::Error,
    },
    #[error("no passphrase was given for SSH identity {}", path.display())]
    PassphraseCancelled { path: PathBuf },
    #[error("no password was given for {account}")]
    PasswordCancelled { account: String },
    #[error("failed to decrypt SSH identity {}", path.display())]
    DecryptKey {
        path: PathBuf,
        #[source]
        source: keys::Error,
    },
    #[error("SSH connection to {host}:{port} failed")]
    Connect {
        host: String,
        port: u16,
        #[source]
        source: russh::Error,
    },
    #[error("SSH connection to jump server failed")]
    ConnectJump(#[source] russh::Error),
    #[error("failed to open SSH jump channel to target {host}:{port}")]
    JumpChannel {
        host: String,
        port: u16,
        #[source]
        source: russh::Error,
    },
    #[error("SSH connection to target {host}:{port} via jump server failed")]
    ConnectViaJump {
        host: String,
        port: u16,
        #[source]
        source: russh::Error,
    },
    #[error(
        "the SSH host key of {host} does not match line {line} of {}: possible \
         man-in-the-middle attack, refusing to connect",
        known_hosts.display()
    )]
    HostKeyChanged {
        host: String,
        line: usize,
        known_hosts: PathBuf,
    },
    #[error("the SSH host key of {host} was not trusted")]
    HostKeyNotTrusted { host: String },
    #[error("SSH agent authentication failed")]
    AgentAuth(#[source] russh::AgentAuthError),
    #[error("SSH authentication request failed")]
    AuthRequest(#[source] russh::Error),
    #[error("SSH authentication failed for user {user}")]
    AuthRejected { user: String },
    #[error("cannot bind local port {port}")]
    BindLocal {
        port: u16,
        #[source]
        source: std::io::Error,
    },
    #[error("SSH session is closed")]
    SessionClosed,
    #[error("failed to open SSH direct-tcpip channel to remote port {port}")]
    ForwardChannel {
        port: u16,
        #[source]
        source: russh::Error,
    },
    #[error("SSH port forwarding failed")]
    Forward(#[source] std::io::Error),
    #[error("failed to open SSH exec channel")]
    ExecChannel(#[source] russh::Error),
    #[error("failed to execute remote command")]
    Exec(#[source] russh::Error),
    #[error("remote command returned non-UTF-8 stdout")]
    NonUtf8Output(#[source] std::string::FromUtf8Error),
}

impl SshError {
    /// User-facing category of this error.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::EmptyHost | Self::ZeroPort => ErrorKind::Config,
            Self::LoadKey { .. } | Self::PassphraseCancelled { .. } | Self::DecryptKey { .. } => {
                ErrorKind::Identity
            }
            Self::HostKeyChanged { .. } | Self::HostKeyNotTrusted { .. } => {
                ErrorKind::HostVerification
            }
            Self::Connect { source, .. }
            | Self::ConnectJump(source)
            | Self::ConnectViaJump { source, .. }
                if matches!(source, russh::Error::UnknownKey) =>
            {
                ErrorKind::HostVerification
            }
            Self::AuthRequest(_)
            | Self::AuthRejected { .. }
            | Self::AgentAuth(_)
            | Self::PasswordCancelled { .. } => ErrorKind::Authentication,
            Self::BindLocal { .. } => ErrorKind::LocalPort,
            Self::NonUtf8Output(_) => ErrorKind::Endpoint,
            _ => ErrorKind::Connection,
        }
    }
}

pub type Result<T, E = SshError> = std::result::Result<T, E>;

pub struct LauncherHandler {
    pub known_hosts: PathBuf,
    pub host: String,
    pub port: u16,
    /// How this hop is named in log output; the jump hop is never named by host.
    label: String,
    prompter: Prompter,
    /// Why the host key was refused, read back after `client::connect` fails (the handler
    /// itself is consumed by the failed connection).
    refusal: Arc<std::sync::Mutex<Option<SshError>>>,
}

impl LauncherHandler {
    fn refuse(&self, err: SshError) -> bool {
        if let Ok(mut slot) = self.refusal.lock() {
            *slot = Some(err);
        }
        false
    }
}

impl client::Handler for LauncherHandler {
    type Error = russh::Error;

    #[allow(
        clippy::unused_async_trait_impl,
        reason = "signature is defined by russh::client::Handler"
    )]
    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key,
            PublicKeyOrCertificate::Certificate(_) => return Ok(false),
        };
        let fingerprint = key.fingerprint(HashAlg::default()).to_string();

        match check_known_hosts_path(&self.host, self.port, key, &self.known_hosts) {
            Ok(true) => Ok(true),
            // Not recorded yet (also when known_hosts does not exist): trust on first use,
            // but only after the user has seen and confirmed the fingerprint.
            Ok(false) => {
                let key_type = key.algorithm().to_string();
                eprintln!(
                    "SSH host key for {} is not known yet: {key_type} {fingerprint}",
                    self.label
                );
                if !self
                    .prompter
                    .trust_host(&self.label, &key_type, &fingerprint)
                    .await
                {
                    return Ok(self.refuse(SshError::HostKeyNotTrusted {
                        host: self.label.clone(),
                    }));
                }
                if let Err(err) =
                    learn_known_hosts_path(&self.host, self.port, key, &self.known_hosts)
                {
                    eprintln!(
                        "Trusted {} for this connection, but could not save it to {}: {err}",
                        self.label,
                        self.known_hosts.display()
                    );
                } else {
                    eprintln!(
                        "Added the host key of {} to {}",
                        self.label,
                        self.known_hosts.display()
                    );
                }
                Ok(true)
            }
            // A changed key is never offered for trust.
            Err(keys::Error::KeyChanged { line }) => {
                eprintln!("Server fingerprint: {fingerprint}");
                Ok(self.refuse(SshError::HostKeyChanged {
                    host: self.label.clone(),
                    line,
                    known_hosts: self.known_hosts.clone(),
                }))
            }
            Err(err) => {
                eprintln!(
                    "Could not validate SSH host key using {}: {err}",
                    self.known_hosts.display()
                );
                eprintln!("Server fingerprint: {fingerprint}");
                Ok(false)
            }
        }
    }
}

pub struct Connection {
    pub session: Arc<client::Handle<LauncherHandler>>,
    /// Kept alive for as long as the target session runs through it.
    jump_session: Option<Arc<client::Handle<LauncherHandler>>>,
}

impl Connection {
    /// The session on the jump server, when the connection goes through one.
    pub fn jump_session(&self) -> Option<&Arc<client::Handle<LauncherHandler>>> {
        self.jump_session.as_ref()
    }
}

/// How one hop authenticates.
pub enum Identity {
    /// The configured key, held by the running ssh-agent (no passphrase needed).
    Agent {
        agent: AgentClient<Box<dyn AgentStream + Send + Unpin>>,
        key: PublicKey,
    },
    /// The configured key, read (and decrypted) from its file.
    Key(Box<russh::keys::PrivateKey>),
    /// The account password, asked for once the server's host key has been verified (it must
    /// never go to an unverified server).
    Password,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Agent { key, .. } => write!(f, "Agent({})", key.fingerprint(HashAlg::default())),
            Self::Key(key) => write!(f, "Key({})", key.fingerprint(HashAlg::default())),
            Self::Password => f.write_str("Password"),
        }
    }
}

const PASSPHRASE_ATTEMPTS: u32 = 3;
const PASSWORD_ATTEMPTS: u32 = 3;

/// Picks the identity for the key file at `path` before connecting, so no prompt can run into
/// the server's login grace time: the ssh-agent if it holds this key, otherwise the file,
/// asking `prompter` for the passphrase if it is encrypted.
pub async fn prepare_identity(path: &Path, prompter: &Prompter) -> Result<Identity> {
    let public = public_key_of(path);
    if let Some(public) = &public
        && let Some(agent) = agent_holding(public).await
    {
        eprintln!("Using the SSH key from ssh-agent");
        return Ok(Identity::Agent {
            agent,
            key: public.clone(),
        });
    }

    match keys::load_secret_key(path, None) {
        Ok(key) => return Ok(Identity::Key(Box::new(key))),
        Err(keys::Error::KeyIsEncrypted) => {}
        Err(source) => {
            return Err(SshError::LoadKey {
                path: path.to_owned(),
                source,
            });
        }
    }
    for attempt in 1..=PASSPHRASE_ATTEMPTS {
        let passphrase =
            prompter
                .passphrase(path)
                .await
                .ok_or_else(|| SshError::PassphraseCancelled {
                    path: path.to_owned(),
                })?;
        match keys::load_secret_key(path, Some(&passphrase)) {
            Ok(key) => return Ok(Identity::Key(Box::new(key))),
            Err(source) if attempt == PASSPHRASE_ATTEMPTS => {
                return Err(SshError::DecryptKey {
                    path: path.to_owned(),
                    source,
                });
            }
            Err(_) => eprintln!("Wrong passphrase for {}, try again", path.display()),
        }
    }
    unreachable!("the last attempt returns")
}

/// The public half of the key file, without decrypting it: OpenSSH keys carry it in the
/// clear; other formats need the `.pub` file next to them.
fn public_key_of(path: &Path) -> Option<PublicKey> {
    keys::PrivateKey::read_openssh_file(path)
        .map(|key| key.public_key().clone())
        .ok()
        .or_else(|| {
            let mut pub_path = path.as_os_str().to_owned();
            pub_path.push(".pub");
            keys::load_public_key(PathBuf::from(pub_path)).ok()
        })
}

/// The running ssh-agent, if there is one and it holds `key`. No agent is not an error.
async fn agent_holding(
    key: &PublicKey,
) -> Option<AgentClient<Box<dyn AgentStream + Send + Unpin>>> {
    let mut agent = connect_agent().await?;
    let identities = agent.request_identities().await.ok()?;
    identities
        .iter()
        .any(|identity| matches!(identity, AgentIdentity::PublicKey { key: held, .. } if held.key_data() == key.key_data()))
        .then_some(agent)
}

#[cfg(unix)]
async fn connect_agent() -> Option<AgentClient<Box<dyn AgentStream + Send + Unpin>>> {
    AgentClient::connect_env()
        .await
        .ok()
        .map(AgentClient::dynamic)
}

#[cfg(windows)]
async fn connect_agent() -> Option<AgentClient<Box<dyn AgentStream + Send + Unpin>>> {
    const OPENSSH_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
    if let Ok(agent) = AgentClient::connect_named_pipe(OPENSSH_AGENT_PIPE).await {
        return Some(agent.dynamic());
    }
    AgentClient::connect_pageant()
        .await
        .ok()
        .map(AgentClient::dynamic)
}

fn client_config() -> Arc<client::Config> {
    Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(300)),
        // A dead link (sleep, Wi-Fi change) is noticed after about 45 s; the GUI reconnects.
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        ..Default::default()
    })
}

/// One SSH hop: where to connect, as whom, and how to verify and authenticate it.
pub struct SshEndpoint<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    pub known_hosts: PathBuf,
    pub identity: Identity,
    pub prompter: Prompter,
}

impl SshEndpoint<'_> {
    /// Splits the endpoint into its host-key verifier and how to sign in.
    /// `label` overrides how the hop is named in logs (used to keep the jump host private).
    fn into_handler(self, label: Option<&str>) -> (LauncherHandler, Login, HostKeyRefusal) {
        let refusal = HostKeyRefusal::default();
        let account = match (label, self.port) {
            (Some(label), _) => format!("{} on {label}", self.user),
            (None, 22) => format!("{}@{}", self.user, self.host),
            (None, port) => format!("{}@{}:{port}", self.user, self.host),
        };
        let label = label.map_or_else(|| format!("{}:{}", self.host, self.port), str::to_owned);
        let login = Login {
            user: self.user.to_owned(),
            account,
            identity: self.identity,
            prompter: self.prompter.clone(),
        };
        let handler = LauncherHandler {
            known_hosts: self.known_hosts,
            host: self.host.to_owned(),
            port: self.port,
            label,
            prompter: self.prompter,
            refusal: Arc::clone(&refusal.0),
        };
        (handler, login, refusal)
    }
}

/// Who signs in to a hop, and how.
struct Login {
    user: String,
    /// `user@host` as shown in a password prompt (the jump hop is not named).
    account: String,
    identity: Identity,
    prompter: Prompter,
}

/// Read side of [`LauncherHandler::refusal`].
#[derive(Default)]
struct HostKeyRefusal(Arc<std::sync::Mutex<Option<SshError>>>);

impl HostKeyRefusal {
    /// The specific host-key refusal if there was one, otherwise `fallback`.
    fn or(self, fallback: SshError) -> SshError {
        self.0
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .unwrap_or(fallback)
    }
}

async fn authenticate(
    mut session: client::Handle<LauncherHandler>,
    login: Login,
) -> Result<Arc<client::Handle<LauncherHandler>>> {
    let Login {
        user,
        account,
        identity,
        prompter,
    } = login;
    let user = user.as_str();
    let rsa_hash = session
        .best_supported_rsa_hash()
        .await
        .map_err(SshError::AuthRequest)?
        .flatten();
    let auth = match identity {
        Identity::Password => {
            password_login(&mut session, user, &account, &prompter).await?;
            return Ok(Arc::new(session));
        }
        Identity::Key(key) => session
            .authenticate_publickey(
                user.to_owned(),
                PrivateKeyWithHashAlg::new(Arc::new(*key), rsa_hash),
            )
            .await
            .map_err(SshError::AuthRequest)?,
        Identity::Agent { mut agent, key } => session
            .authenticate_publickey_with(user.to_owned(), key, rsa_hash, &mut agent)
            .await
            .map_err(SshError::AgentAuth)?,
    };

    if !auth.success() {
        return Err(SshError::AuthRejected {
            user: user.to_owned(),
        });
    }

    Ok(Arc::new(session))
}

/// Password sign-in with up to three attempts on the same connection.
async fn password_login(
    session: &mut client::Handle<LauncherHandler>,
    user: &str,
    account: &str,
    prompter: &Prompter,
) -> Result<()> {
    for attempt in 1..=PASSWORD_ATTEMPTS {
        let password =
            prompter
                .password(account)
                .await
                .ok_or_else(|| SshError::PasswordCancelled {
                    account: account.to_owned(),
                })?;
        let auth = session
            .authenticate_password(user, password.as_str())
            .await
            .map_err(SshError::AuthRequest)?;
        if auth.success() {
            return Ok(());
        }
        if attempt < PASSWORD_ATTEMPTS {
            eprintln!("Wrong password for {account}, try again");
        }
    }
    Err(SshError::AuthRejected {
        user: user.to_owned(),
    })
}

pub async fn connect_direct(endpoint: SshEndpoint<'_>) -> Result<Connection> {
    let (host, port, user) = (endpoint.host, endpoint.port, endpoint.user);
    eprintln!("Connecting directly to {user}@{host}:{port} ...");
    let (handler, login, refusal) = endpoint.into_handler(None);
    let session = client::connect(client_config(), (host, port), handler)
        .await
        .map_err(|source| {
            refusal.or(SshError::Connect {
                host: host.to_owned(),
                port,
                source,
            })
        })?;
    let session = authenticate(session, login).await?;
    Ok(Connection {
        session,
        jump_session: None,
    })
}

pub async fn connect_via_jump(
    jump: SshEndpoint<'_>,
    target: SshEndpoint<'_>,
) -> Result<Connection> {
    let (jump_host, jump_port, jump_user) = (jump.host, jump.port, jump.user);
    let (target_host, target_port, target_user) = (target.host, target.port, target.user);
    eprintln!(
        "Connecting to {target_user}@{target_host}:{target_port} via {jump_user}@{jump_host}:{jump_port} ..."
    );

    let (jump_handler, jump_login, jump_refusal) = jump.into_handler(Some("the jump server"));
    let jump = client::connect(client_config(), (jump_host, jump_port), jump_handler)
        .await
        .map_err(|source| jump_refusal.or(SshError::ConnectJump(source)))?;
    let jump = authenticate(jump, jump_login).await?;

    let channel = jump
        .channel_open_direct_tcpip(target_host, u32::from(target_port), "127.0.0.1", 0)
        .await
        .map_err(|source| SshError::JumpChannel {
            host: target_host.to_owned(),
            port: target_port,
            source,
        })?;
    let stream = channel.into_stream();

    let (target_handler, target_login, target_refusal) = target.into_handler(None);
    let target = client::connect_stream(client_config(), stream, target_handler)
        .await
        .map_err(|source| {
            target_refusal.or(SshError::ConnectViaJump {
                host: target_host.to_owned(),
                port: target_port,
                source,
            })
        })?;
    let target = authenticate(target, target_login).await?;

    Ok(Connection {
        session: target,
        jump_session: Some(jump),
    })
}

pub async fn bind_local(port: u16) -> Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| SshError::BindLocal { port, source })
}

/// Health of one forwarded port, shared by all its connections.
///
/// While Claude Science restarts (for example after a self-update) every browser request
/// fails to open a channel. Logging each one floods the log, so only the first failure and
/// the recovery are reported.
#[derive(Debug, Default)]
struct ForwardHealth {
    failures: AtomicU64,
}

impl ForwardHealth {
    /// Records a failed channel open; returns `true` for the first failure of an outage.
    fn record_failure(&self) -> bool {
        self.failures.fetch_add(1, Ordering::Relaxed) == 0
    }

    /// Records a successful channel open; returns the number of failures it ends, if any.
    fn record_success(&self) -> Option<u64> {
        let failures = self.failures.swap(0, Ordering::Relaxed);
        (failures > 0).then_some(failures)
    }
}

pub async fn forward_listener(
    listener: TcpListener,
    session: Arc<client::Handle<LauncherHandler>>,
    remote_port: u16,
) -> Result<()> {
    let health = Arc::new(ForwardHealth::default());
    loop {
        let (socket, peer) = listener.accept().await.map_err(SshError::Forward)?;
        let session = Arc::clone(&session);
        let health = Arc::clone(&health);
        tokio::spawn(async move {
            let channel = match open_forward_channel(&session, remote_port).await {
                Ok(channel) => channel,
                Err(err) => {
                    if health.record_failure() {
                        eprintln!(
                            "Claude Science is not reachable on remote port {remote_port} \
                             (it may be restarting, e.g. after an update): {err:#}"
                        );
                    }
                    return;
                }
            };
            if let Some(failures) = health.record_success() {
                eprintln!(
                    "Claude Science is reachable again on remote port {remote_port} \
                     ({failures} connection attempt(s) failed meanwhile)"
                );
            }
            if let Err(err) = pipe(socket, channel).await {
                eprintln!("forward {peer} -> remote 127.0.0.1:{remote_port} failed: {err:#}");
            }
        });
    }
}

pub async fn open_forward_channel(
    session: &client::Handle<LauncherHandler>,
    remote_port: u16,
) -> Result<russh::Channel<client::Msg>> {
    if session.is_closed() {
        return Err(SshError::SessionClosed);
    }
    session
        .channel_open_direct_tcpip("127.0.0.1", u32::from(remote_port), "127.0.0.1", 0)
        .await
        .map_err(|source| SshError::ForwardChannel {
            port: remote_port,
            source,
        })
}

async fn pipe(mut local: TcpStream, channel: russh::Channel<client::Msg>) -> Result<()> {
    let mut remote = channel.into_stream();
    tokio::io::copy_bidirectional(&mut local, &mut remote)
        .await
        .map_err(SshError::Forward)?;
    let _ = remote.shutdown().await;
    Ok(())
}

pub async fn remote_exec(
    session: &client::Handle<LauncherHandler>,
    command: &str,
) -> Result<(String, String, Option<u32>)> {
    let channel = session
        .channel_open_session()
        .await
        .map_err(SshError::ExecChannel)?;

    channel.exec(true, command).await.map_err(SshError::Exec)?;
    capture_channel(channel).await
}

async fn capture_channel(
    mut channel: russh::Channel<russh::client::Msg>,
) -> Result<(String, String, Option<u32>)> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_status = None;

    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, ext: 1 } => stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status: code } => {
                exit_status = Some(code);
            }
            // The exit status usually follows EOF; only Close ends the channel.
            ChannelMsg::Close => break,
            _ => {}
        }
    }

    Ok((
        String::from_utf8(stdout).map_err(SshError::NonUtf8Output)?,
        String::from_utf8_lossy(&stderr).into_owned(),
        exit_status,
    ))
}

pub async fn disconnect(session: &client::Handle<LauncherHandler>) {
    let _ = session
        .disconnect(Disconnect::ByApplication, "launcher stopped", "en")
        .await;
}

pub fn validate_endpoint(host: &str, port: u16) -> Result<()> {
    if host.is_empty() {
        return Err(SshError::EmptyHost);
    }
    if port == 0 {
        return Err(SshError::ZeroPort);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ForwardHealth;

    #[test]
    fn outage_is_reported_once_and_recovery_counts_failures() {
        let health = ForwardHealth::default();
        assert_eq!(health.record_success(), None);
        assert!(health.record_failure());
        assert!(!health.record_failure());
        assert!(!health.record_failure());
        assert_eq!(health.record_success(), Some(3));
        assert_eq!(health.record_success(), None);
        assert!(health.record_failure(), "a new outage is reported again");
    }
}
