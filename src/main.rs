// Windows: no console window for the GUI; CLI commands attach to the terminal (see console.rs).
#![cfg_attr(windows, windows_subsystem = "windows")]
// Android loads this file as a library (android/Cargo.toml): `main` is then only the worker's.
#![cfg_attr(target_os = "android", allow(dead_code))]

#[cfg(target_os = "android")]
mod android;
mod browser;
mod config;
mod console;
mod desktop;
mod error;
mod gui;
mod instance;
mod niri;
mod prompt;
mod routing;
mod setup;
mod ssh;
#[cfg_attr(target_os = "android", path = "tray_android.rs")]
mod tray;
mod update;
mod url;
mod usage;

/// Application ID: Wayland app ID, tray ID, macOS bundle ID and autostart entry name.
/// (`packaging/macos/build-app.sh` repeats it for the bundle.)
pub const APP_ID: &str = "io.github.corvinux.claude-science-launcher";

/// The program the GUI starts as its worker (`url`, `setup`): this executable.
#[cfg(not(target_os = "android"))]
pub(crate) fn worker_executable() -> std::io::Result<PathBuf> {
    std::env::current_exe()
}

/// On Android the same program, shipped as a native library (see `android.rs`).
#[cfg(target_os = "android")]
pub(crate) use android::worker_executable;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use config::{
    Config, ConfigError, ResolvedRoute, RouteType, resolve_config_path, resolve_identity_file,
    resolve_known_hosts, resolve_target,
};
use std::process::ExitCode;
use std::{io::Write, net::IpAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc as tokio_mpsc;
use tokio::time::{MissedTickBehavior, interval};

#[derive(Parser, Debug)]
#[command(
    name = "claude-science-launcher",
    version,
    about = "Cross-platform single-binary launcher for remote Claude Science over SSH"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[arg(short, long, global = true)]
    target: Option<String>,

    #[arg(long, env = "CLAUDE_SCIENCE_LAUNCHER_CONFIG", global = true)]
    config: Option<PathBuf>,
}

// Parsed once per run; boxing the `setup` arguments would only complicate the clap derive.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand, Debug)]
enum Command {
    /// Launch the native desktop GUI.
    Gui,
    /// Connect to Claude Science, create the SSH tunnel, and open the default browser.
    Run,
    /// Connect to Claude Science, print the rewritten local URL, and keep the tunnel alive.
    Url,
    /// List configured targets.
    List,
    /// Print the selected target configuration.
    Config,
    /// Show local addresses and the route selected for the target.
    Diagnose,
    /// Print the plan usage limits reported by Claude Science, then disconnect.
    Usage {
        /// Print JSON instead of a summary.
        #[arg(long)]
        json: bool,
    },
    /// First-run setup on a server (run by the GUI's setup form): verify the host, sign in,
    /// optionally install a launcher key, and find Claude Science. Prints a `CSL-SETUP` line.
    #[command(hide = true)]
    Setup {
        #[arg(long)]
        host: String,
        #[arg(long, default_value_t = 22)]
        ssh_port: u16,
        #[arg(long)]
        user: String,
        #[arg(long, value_enum, default_value_t)]
        sign_in: setup::SignIn,
        /// SSH key for `--sign-in key` (default: the usual `~/.ssh/id_*`).
        #[arg(long)]
        identity_file: Option<PathBuf>,
        /// Candidate path of the `claude-science` program on the server (repeatable).
        #[arg(long)]
        claude_science: Vec<String>,
        /// Candidate Claude Science data directory on the server (repeatable).
        #[arg(long)]
        data_dir: Vec<String>,
        /// Install Claude Science in the account and start it as a service if it is missing
        /// or not running.
        #[arg(long)]
        install: bool,
        /// The installer script for `--install`.
        #[arg(long, default_value = setup::OFFICIAL_INSTALLER, hide = true)]
        installer_url: String,
        /// Connect through this jump server, written as user@host or user@host:port.
        #[arg(long)]
        jump: Option<config::JumpHost>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    // The GUI's worker talks over pipes and must not attach to any console.
    if std::env::var_os("CLAUDE_SCIENCE_LAUNCHER_WORKER").is_none() {
        console::attach_parent_console();
    }
    match run_cli(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        // The GUI reads this exit code to classify a worker failure (see error.rs).
        Err(err) => error::report(&err),
    }
}

async fn run_cli(cli: Cli) -> Result<()> {
    let config_path = resolve_config_path(cli.config)?;
    let command = cli.command.unwrap_or(Command::Gui);

    match command {
        Command::Gui => return gui::run(config_path),
        // Runs before there is a configuration.
        Command::Setup {
            host,
            ssh_port,
            user,
            sign_in,
            identity_file,
            claude_science,
            data_dir,
            install,
            installer_url,
            jump,
        } => {
            let request = setup::SetupRequest {
                host,
                ssh_port,
                user,
                sign_in,
                identity_file,
                claude_science,
                data_dir,
                install: install.then_some(installer_url),
                jump,
            };
            let prompter = match worker_stdin() {
                Some((_control, answers)) => {
                    prompt::Prompter::Worker(Arc::new(tokio::sync::Mutex::new(answers)))
                }
                None => prompt::Prompter::Terminal,
            };
            let report = setup::run(&request, &prompter).await?;
            return setup::print_report(&report);
        }
        _ => {}
    }

    let config = Config::load(&config_path).with_context(|| {
        format!(
            "cannot load launcher configuration from {}",
            config_path.display()
        )
    })?;

    match command {
        Command::Gui | Command::Setup { .. } => unreachable!("handled above"),
        Command::Run => run(&config, cli.target.as_deref(), true).await?,
        Command::Url => run(&config, cli.target.as_deref(), false).await?,
        Command::List => list_targets(&config),
        Command::Config => print_target(&config, cli.target.as_deref())?,
        Command::Diagnose => diagnose(&config, cli.target.as_deref())?,
        Command::Usage { json } => print_usage(&config, cli.target.as_deref(), json).await?,
    }

    Ok(())
}

fn list_targets(config: &Config) {
    for target in &config.targets {
        let marker = if config.default_target.as_deref() == Some(target.name.as_str()) {
            "*"
        } else {
            " "
        };
        println!(
            "{marker} {}  ({} / {}, route={})",
            target.name, target.server, target.user, target.route
        );
    }
}

fn print_target(config: &Config, requested: Option<&str>) -> Result<()> {
    let target = resolve_target(config, requested)?;
    println!("{}", toml::to_string_pretty(target)?);
    Ok(())
}

fn diagnose(config: &Config, requested: Option<&str>) -> Result<()> {
    let target = resolve_target(config, requested)?;
    let server = config.server_for(target)?;
    let local_ips = routing::local_ip_addresses()?;
    let resolved = config.resolve_route(target, &local_ips)?;
    let route = config.route_for(&target.route)?;

    println!("Target:       {}", target.name);
    println!("Server:       {}", target.server);
    println!("Remote SSH:   {}:{}", server.host, server.ssh_port);
    println!("User:         {}", target.user);
    println!("Configured:   route={} ({:?})", route.name, route.kind);
    println!();
    println!("Local addresses:");
    for ip in &local_ips {
        println!("  {ip}");
    }
    println!();
    if route.kind == RouteType::Auto {
        println!("Direct CIDRs:");
        for cidr in &route.direct_cidrs {
            println!("  {cidr}");
        }
        if let Some(matched) = matching_direct_cidr(&route.direct_cidrs, &local_ips) {
            println!("Direct match: {matched}");
        } else {
            println!("Direct match: none");
        }
        println!(
            "Fallback:     {}",
            route.fallback.as_deref().unwrap_or("<none>")
        );
    }

    println!("Selected transport: {}", format_resolved_route(&resolved));
    Ok(())
}

fn matching_direct_cidr(cidr_values: &[String], local_ips: &[IpAddr]) -> Option<String> {
    let nets = config::parse_ip_cidrs(cidr_values).ok()?;
    for ip in local_ips {
        for net in &nets {
            if net.contains(ip) {
                return Some(format!("{ip} in {net}"));
            }
        }
    }
    None
}

fn format_resolved_route(route: &ResolvedRoute) -> String {
    match route {
        ResolvedRoute::Direct => "direct".to_owned(),
        ResolvedRoute::Jump { jump_server } => format!("jump via {jump_server}"),
    }
}

/// Resolves the route for `target` and opens the SSH connection (directly or via the jump server).
async fn connect(
    config: &Config,
    target: &config::Target,
    prompter: &prompt::Prompter,
) -> Result<ssh::Connection> {
    let server = config.server_for(target)?;
    ssh::validate_endpoint(&server.host, server.ssh_port)?;

    let local_ips = routing::local_ip_addresses()?;
    let resolved_route = config.resolve_route(target, &local_ips)?;

    eprintln!(
        "Target {} → {}",
        target.name,
        format_resolved_route(&resolved_route)
    );

    let target_known_hosts = resolve_known_hosts(target.known_hosts.as_deref())?;
    let target_identity = match target.auth {
        config::Auth::Key => {
            let path = resolve_identity_file(target.identity_file.as_deref())?;
            ssh::prepare_identity(&path, prompter).await?
        }
        config::Auth::Password => ssh::Identity::Password,
    };

    let target_endpoint = ssh::SshEndpoint {
        host: &server.host,
        port: server.ssh_port,
        user: &target.user,
        known_hosts: target_known_hosts,
        identity: target_identity,
        prompter: prompter.clone(),
    };

    let connection = match resolved_route {
        ResolvedRoute::Direct => ssh::connect_direct(target_endpoint).await?,
        ResolvedRoute::Jump { jump_server } => {
            let jump = config
                .server_named(&jump_server)
                .ok_or(ConfigError::JumpServerNotConfigured)?;
            let jump_user = jump
                .user
                .as_deref()
                .ok_or(ConfigError::JumpServerWithoutUser)?;
            let jump_identity_path = resolve_identity_file(jump.identity_file.as_deref())?;
            let jump_known_hosts = resolve_known_hosts(jump.known_hosts.as_deref())?;
            let jump_identity = ssh::prepare_identity(&jump_identity_path, prompter).await?;

            let jump_endpoint = ssh::SshEndpoint {
                host: &jump.host,
                port: jump.ssh_port,
                user: jump_user,
                known_hosts: jump_known_hosts,
                identity: jump_identity,
                prompter: prompter.clone(),
            };
            ssh::connect_via_jump(jump_endpoint, target_endpoint).await?
        }
    };
    Ok(connection)
}

async fn run(config: &Config, requested: Option<&str>, open_browser: bool) -> Result<()> {
    let target = resolve_target(config, requested)?;
    // The GUI worker's stdin carries both control commands and prompt answers; it is read from
    // here on, before connecting, so that host-key and passphrase questions can be answered.
    let (mut control_rx, prompter) = match worker_stdin() {
        Some((control, answers)) => (
            Some(control),
            prompt::Prompter::Worker(Arc::new(tokio::sync::Mutex::new(answers))),
        ),
        None => (None, prompt::Prompter::Terminal),
    };
    let connection = connect(config, target, &prompter).await?;

    // Claude Science currently expects its app/sandbox ports to be identical
    // on the client and the remote daemon. A zero local port therefore means
    // "use the corresponding remote port", not an ephemeral port.
    let local_app_bind_port = if target.local_app_port == 0 {
        target.remote_app_port
    } else {
        target.local_app_port
    };
    let local_sandbox_bind_port = if target.local_sandbox_port == 0 {
        target.remote_sandbox_port
    } else {
        target.local_sandbox_port
    };

    let app_listener = ssh::bind_local(local_app_bind_port).await?;
    let sandbox_listener = ssh::bind_local(local_sandbox_bind_port).await?;
    let local_app_port = app_listener.local_addr()?.port();
    let local_sandbox_port = sandbox_listener.local_addr()?.port();

    eprintln!(
        "Forwarding: local 127.0.0.1:{} → remote 127.0.0.1:{} (app), local 127.0.0.1:{} → remote 127.0.0.1:{} (sandbox)",
        local_app_port, target.remote_app_port, local_sandbox_port, target.remote_sandbox_port
    );

    let app_task = tokio::spawn(ssh::forward_listener(
        app_listener,
        Arc::clone(&connection.session),
        target.remote_app_port,
    ));
    let sandbox_task = tokio::spawn(ssh::forward_listener(
        sandbox_listener,
        Arc::clone(&connection.session),
        target.remote_sandbox_port,
    ));

    let local_url = fetch_local_url(
        &connection.session,
        &target.claude_science,
        &target.data_dir,
        target.remote_app_port,
        local_app_port,
    )
    .await;

    let local_url = match local_url {
        Ok(url) => url,
        Err(err) => {
            app_task.abort();
            sandbox_task.abort();
            ssh::disconnect(&connection.session).await;
            return Err(err);
        }
    };

    if open_browser {
        webbrowser::open(&local_url).context("failed to open the default web browser")?;
        eprintln!("Claude Science opened in the default browser.");
        eprintln!("Keep this launcher process running while Claude Science is in use.");
    } else {
        println!("{local_url}");
        let _ = std::io::stdout().flush();
        eprintln!("Keep this process running while Claude Science is in use.");
    }

    let mut ticker = interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

    // Only the GUI worker polls usage; its stdout is a protocol, a terminal's is not.
    let usage_refresh = Arc::new(tokio::sync::Notify::new());
    let usage_task = control_rx.is_some().then(|| {
        tokio::spawn(poll_usage(
            Arc::clone(&connection.session),
            UsageSource::from(target),
            Arc::clone(&usage_refresh),
        ))
    });

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                eprintln!("Stopping Claude Science tunnel ...");
                break;
            }
            command = next_control_command(&mut control_rx) => {
                match command.as_deref() {
                    Some("refresh") => {
                        match fetch_local_url(
                            &connection.session,
                            &target.claude_science,
                            &target.data_dir,
                            target.remote_app_port,
                            local_app_port,
                        ).await {
                            Ok(local_url) => {
                                println!("{local_url}");
                                let _ = std::io::stdout().flush();
                            }
                            Err(err) => {
                                eprintln!("Failed to refresh Claude Science URL: {err:#}");
                            }
                        }
                    }
                    Some("usage") => usage_refresh.notify_one(),
                    Some(other) => {
                        eprintln!("Ignoring unknown worker command: {other}");
                    }
                    None => {}
                }
            }
            _ = ticker.tick() => {
                if connection.session.is_closed() {
                    // Also when keepalives went unanswered (a dead link, or a suspended Android app).
                    eprintln!("SSH connection lost (closed by the server, or no answer for 45 s).");
                    break;
                }
            }
        }
    }

    app_task.abort();
    sandbox_task.abort();
    if let Some(task) = usage_task {
        task.abort();
    }
    ssh::disconnect(&connection.session).await;
    Ok(())
}

/// What the usage reader needs from a target.
#[derive(Debug, Clone)]
struct UsageSource {
    claude_science: String,
    data_dir: String,
    remote_app_port: u16,
}

impl From<&config::Target> for UsageSource {
    fn from(target: &config::Target) -> Self {
        Self {
            claude_science: target.claude_science.clone(),
            data_dir: target.data_dir.clone(),
            remote_app_port: target.remote_app_port,
        }
    }
}

const USAGE_POLL_INTERVAL: Duration = Duration::from_mins(5);

/// Reports usage to the GUI every [`USAGE_POLL_INTERVAL`] and on request. Failures are logged
/// once per outage and reported as `null`, which hides the usage card.
async fn poll_usage(
    session: Arc<russh::client::Handle<ssh::LauncherHandler>>,
    source: UsageSource,
    refresh: Arc<tokio::sync::Notify>,
) {
    let mut client = usage::UsageClient::new(source.remote_app_port);
    let mut failing = false;
    loop {
        let usage = match read_usage(&session, &mut client, &source).await {
            Ok(usage) => {
                failing = false;
                Some(usage)
            }
            Err(err) => {
                if !failing {
                    eprintln!("Plan usage unavailable: {err:#}");
                    failing = true;
                }
                None
            }
        };
        match serde_json::to_string(&usage) {
            Ok(json) => {
                println!("{}{json}", usage::WORKER_LINE_PREFIX);
                let _ = std::io::stdout().flush();
            }
            Err(err) => eprintln!("Failed to encode plan usage: {err}"),
        }
        tokio::select! {
            () = tokio::time::sleep(USAGE_POLL_INTERVAL) => {}
            () = refresh.notified() => {}
        }
    }
}

/// Reads usage, logging in first if needed and once more if the session expired (a Claude
/// Science restart, e.g. after an update, invalidates it).
async fn read_usage(
    session: &russh::client::Handle<ssh::LauncherHandler>,
    client: &mut usage::UsageClient,
    source: &UsageSource,
) -> Result<usage::Usage> {
    if client.is_logged_in() {
        match client.fetch(session).await {
            Err(usage::UsageError::Unauthorized) => {}
            other => return Ok(other?),
        }
    }
    let nonce = mint_nonce(session, source).await?;
    client.login(session, &nonce).await?;
    Ok(client.fetch(session).await?)
}

/// Gets a fresh one-time login nonce from `claude-science url` (separate from the browser's).
async fn mint_nonce(
    session: &russh::client::Handle<ssh::LauncherHandler>,
    source: &UsageSource,
) -> Result<String> {
    let login_url = fetch_local_url(
        session,
        &source.claude_science,
        &source.data_dir,
        source.remote_app_port,
        source.remote_app_port,
    )
    .await?;
    let login_url = ::url::Url::parse(&login_url).context("invalid Claude Science login URL")?;
    login_url
        .query_pairs()
        .find_map(|(key, value)| (key == "nonce").then(|| value.into_owned()))
        .context("Claude Science login URL has no nonce")
}

async fn print_usage(config: &Config, requested: Option<&str>, json: bool) -> Result<()> {
    let target = resolve_target(config, requested)?;
    let connection = connect(config, target, &prompt::Prompter::Terminal).await?;
    let mut client = usage::UsageClient::new(target.remote_app_port);
    let result = read_usage(&connection.session, &mut client, &UsageSource::from(target)).await;
    ssh::disconnect(&connection.session).await;
    let usage = result?;

    if json {
        println!("{}", serde_json::to_string_pretty(&usage)?);
        return Ok(());
    }
    for limit in &usage.limits {
        let resets = limit
            .resets_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map(|at| {
                format!(
                    ", resets {}",
                    at.with_timezone(&chrono::Local).format("%a %d.%m. %H:%M")
                )
            })
            .unwrap_or_default();
        println!("{:<24} {:>5.1} %{resets}", limit.label(), limit.percent);
    }
    if let Some(spend) = &usage.spend {
        let state = if spend.enabled { "on" } else { "off" };
        let limit = spend
            .limit
            .as_ref()
            .map(|limit| format!(" of {limit}"))
            .unwrap_or_default();
        println!(
            "{:<24} {}{limit} (usage credits {state})",
            "Extra usage", spend.used
        );
    }
    Ok(())
}

/// `claude-science url`'s exit status when no daemon runs for the data folder.
const NO_DAEMON_EXIT: u32 = 4;
/// Two seconds apart: up to 20 s for a daemon that starts with the sign-in.
const NO_DAEMON_ATTEMPTS: u32 = 10;

async fn fetch_local_url(
    session: &russh::client::Handle<ssh::LauncherHandler>,
    claude_science: &str,
    data_dir: &str,
    remote_app_port: u16,
    local_app_port: u16,
) -> Result<String> {
    let command = format!(
        "{} url --data-dir {}",
        shell_quote(claude_science),
        shell_quote(data_dir),
    );

    // Without lingering, the user's services (Claude Science among them) start only with
    // this sign-in, so give the daemon a moment before reporting that none runs.
    let mut attempts = 0;
    let (stdout, stderr, exit_status) = loop {
        let result = ssh::remote_exec(session, &command).await?;
        attempts += 1;
        if result.2 != Some(NO_DAEMON_EXIT) || attempts >= NO_DAEMON_ATTEMPTS {
            break result;
        }
        if attempts == 1 {
            eprintln!("Waiting for Claude Science to start on the server ...");
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    };

    if let Some(code) = exit_status
        && code != 0
    {
        let stderr = compact_remote_error(&stderr);
        return Err(if stderr.is_empty() {
            url::EndpointError::RemoteFailedSilently { code }
        } else {
            url::EndpointError::RemoteFailed { code, stderr }
        }
        .into());
    }

    let combined_output = format!("{stdout}\n{stderr}");
    url::extract_and_rewrite(&combined_output, remote_app_port, local_app_port).with_context(|| {
        format!(
            "remote claude-science url did not return a usable local URL (exit={exit_status:?})"
        )
    })
}

fn compact_remote_error(stderr: &str) -> String {
    let text = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" ");
    text.chars().take(500).collect()
}

/// In GUI-worker mode, reads stdin on a background task: answers to prompts go to the second
/// channel, every other non-empty line is a control command (`refresh`, `usage`).
fn worker_stdin() -> Option<(
    tokio_mpsc::UnboundedReceiver<String>,
    tokio_mpsc::UnboundedReceiver<prompt::Answer>,
)> {
    std::env::var_os("CLAUDE_SCIENCE_LAUNCHER_WORKER")?;

    let (control_tx, control_rx) = tokio_mpsc::unbounded_channel();
    let (answer_tx, answer_rx) = tokio_mpsc::unbounded_channel();
    // A plain thread, not `tokio::io::stdin`: tokio's blocking stdin read would keep the runtime
    // (and so the worker process) alive after `main` returns, e.g. after a connection error.
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(std::io::Result::ok) {
            // An answer line can hold a passphrase: wipe it once it has been parsed.
            let line = zeroize::Zeroizing::new(line);
            if let Some(answer) = prompt::parse_answer(&line) {
                let _ = answer_tx.send(answer);
                continue;
            }
            let command = line.trim();
            if !command.is_empty() && control_tx.send(command.to_owned()).is_err() {
                break;
            }
        }
    });
    Some((control_rx, answer_rx))
}

async fn next_control_command(
    receiver: &mut Option<tokio_mpsc::UnboundedReceiver<String>>,
) -> Option<String> {
    match receiver {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Quotes a value for the remote POSIX shell. A leading `~/` stays outside the quotes as
/// `"$HOME"/` so that paths such as `~/.claude-science` mean the remote user's home.
pub(crate) fn shell_quote(value: &str) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    match value.strip_prefix("~/") {
        Some(rest) => format!("\"$HOME\"/{}", quote(rest)),
        None => quote(value),
    }
}

#[cfg(test)]
mod tests {
    use super::shell_quote;

    #[test]
    fn shell_quote_expands_only_a_leading_home() {
        assert_eq!(shell_quote("/opt/cs"), "'/opt/cs'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(
            shell_quote("~/.claude-science"),
            "\"$HOME\"/'.claude-science'"
        );
        assert_eq!(shell_quote("a/~/b"), "'a/~/b'");
    }
}
