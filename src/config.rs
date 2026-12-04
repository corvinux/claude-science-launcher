//! Launcher configuration: servers, routes and targets loaded from `config.toml`.

use crate::error::ErrorKind;
use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

/// Everything that can go wrong while loading, validating or looking up configuration,
/// including locating the SSH identity and `known_hosts` files it refers to.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed reading configuration {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid TOML in {}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("duplicate {kind} name: {name}")]
    DuplicateName { kind: &'static str, name: String },
    #[error("server name and host must not be empty")]
    EmptyServer,
    #[error("write the jump server as user@host or user@host:port (got \"{value}\")")]
    InvalidJumpHost { value: String },
    #[error("server {server} has invalid ssh_port=0")]
    ZeroSshPort { server: String },
    #[error("route name must not be empty")]
    EmptyRouteName,
    #[error("direct route {route} must not define jump_server, direct_cidrs, or fallback")]
    DirectRouteExtras { route: String },
    #[error("jump route {route} must define jump_server")]
    MissingJumpServer { route: String },
    #[error("route {route} references an unknown jump server")]
    UnknownJumpServer { route: String },
    #[error("jump route {route} must not define direct_cidrs or fallback")]
    JumpRouteExtras { route: String },
    #[error("auto route {route} must define at least one direct_cidrs entry")]
    MissingDirectCidrs { route: String },
    #[error("invalid CIDR {cidr} in route {route}")]
    InvalidCidr {
        route: String,
        cidr: String,
        #[source]
        source: ipnet::AddrParseError,
    },
    #[error("auto route {route} must define fallback")]
    MissingFallback { route: String },
    #[error("auto route {route} cannot fall back to itself")]
    SelfFallback { route: String },
    #[error("route {route} references unknown fallback route {fallback}")]
    UnknownFallback { route: String, fallback: String },
    #[error("auto route {route} must not define jump_server; use fallback")]
    AutoRouteJumpServer { route: String },
    #[error("target {target} contains an empty required field")]
    EmptyTargetField { target: String },
    #[error("target {target} must have non-zero remote ports")]
    ZeroRemotePort { target: String },
    #[error("target {target} app and sandbox remote ports must differ")]
    SameRemotePorts { target: String },
    #[error("target {target} fixed local ports must differ")]
    SameLocalPorts { target: String },
    #[error("target {target} references unknown server {server}")]
    UnknownServer { target: String, server: String },
    #[error("target {target} references unknown route {route}")]
    UnknownTargetRoute { target: String, route: String },
    #[error("default_target {target} does not exist")]
    UnknownDefaultTarget { target: String },
    #[error("route not found: {route}")]
    UnknownRoute { route: String },
    #[error("route dependency cycle detected at {route}")]
    RouteCycle { route: String },
    #[error("jump server for route is not configured")]
    JumpServerNotConfigured,
    #[error("jump server must define user")]
    JumpServerWithoutUser,
    #[error("configuration contains no targets")]
    NoTargets,
    #[error("target not found: {target}")]
    UnknownTarget { target: String },
    #[error("cannot determine platform config directory")]
    NoConfigDir,
    #[error("cannot determine home directory")]
    NoHomeDir,
    #[error("no SSH private key found in ~/.ssh (tried id_ed25519, id_ecdsa, id_rsa)")]
    NoIdentityFile,
    #[error("cannot write configuration {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot serialize the configuration")]
    Serialize(#[source] toml::ser::Error),
}

impl ConfigError {
    /// User-facing category of this error.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::NoIdentityFile => ErrorKind::Identity,
            Self::RouteCycle { .. } | Self::UnknownRoute { .. } => ErrorKind::Route,
            _ => ErrorKind::Config,
        }
    }
}

pub type Result<T, E = ConfigError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub default_target: Option<String>,
    #[serde(default)]
    pub browser: BrowserConfig,
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum BrowserMode {
    #[default]
    Managed,
    Default,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BrowserConfig {
    #[serde(default)]
    pub mode: BrowserMode,
    /// Optional managed-browser executable/path. When unset, the launcher
    /// discovers a suitable browser, preferring the platform default where
    /// practical.
    #[serde(default)]
    pub executable: Option<PathBuf>,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            mode: BrowserMode::Managed,
            executable: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Server {
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub identity_file: Option<PathBuf>,
    #[serde(default)]
    pub known_hosts: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Route {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: RouteType,
    #[serde(default)]
    pub jump_server: Option<String>,
    #[serde(default)]
    pub direct_cidrs: Vec<String>,
    #[serde(default)]
    pub fallback: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RouteType {
    Direct,
    Jump,
    Auto,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Target {
    pub name: String,
    pub server: String,
    pub user: String,
    pub route: String,
    pub remote_app_port: u16,
    pub remote_sandbox_port: u16,
    #[serde(default)]
    pub local_app_port: u16,
    #[serde(default)]
    pub local_sandbox_port: u16,
    pub data_dir: String,
    pub claude_science: String,
    #[serde(default)]
    pub identity_file: Option<PathBuf>,
    #[serde(default)]
    pub known_hosts: Option<PathBuf>,
    /// How the user signs in to the target server (a jump server always uses a key).
    #[serde(default, skip_serializing_if = "Auth::is_key")]
    pub auth: Auth,
}

/// Sign-in method for a target.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    /// SSH key (`identity_file`, or the usual `~/.ssh/id_*`), via ssh-agent when it holds it.
    #[default]
    Key,
    /// The account password, asked for on every connection (remembered in memory only, for
    /// reconnecting).
    Password,
}

impl Auth {
    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    fn is_key(&self) -> bool {
        *self == Self::Key
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedRoute {
    Direct,
    Jump { jump_server: String },
}

const fn default_ssh_port() -> u16 {
    22
}

/// What the first-run setup asks for: one server reached directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleSetup {
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    /// `None`: the usual `~/.ssh/id_*` key.
    pub identity_file: Option<PathBuf>,
    pub auth: Auth,
    pub remote_app_port: u16,
    pub remote_sandbox_port: u16,
    /// Remote paths; a leading `~/` means the remote user's home.
    pub claude_science: String,
    pub data_dir: String,
    /// Connect through this jump server; it signs in with the same key as the target.
    pub jump: Option<JumpHost>,
}

/// A jump server written as `user@host` or `user@host:port`, as the first-run setup takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpHost {
    pub user: String,
    pub host: String,
    pub ssh_port: u16,
}

impl std::str::FromStr for JumpHost {
    type Err = ConfigError;

    fn from_str(text: &str) -> Result<Self> {
        let invalid = || ConfigError::InvalidJumpHost {
            value: text.to_owned(),
        };
        let (user, address) = text.trim().split_once('@').ok_or_else(invalid)?;
        // A bare IPv6 address has colons of its own; only `host:port` with one colon has a port.
        let (host, ssh_port) = match address.split_once(':') {
            Some((host, port)) if !port.contains(':') => {
                let port = port.parse().ok().filter(|port| *port != 0);
                (host, port.ok_or_else(invalid)?)
            }
            _ => (address, default_ssh_port()),
        };
        let valid = |part: &str| !part.is_empty() && !part.contains(char::is_whitespace);
        if !valid(user) || !valid(host) || host.contains('@') {
            return Err(invalid());
        }
        Ok(Self {
            user: user.to_owned(),
            host: host.to_owned(),
            ssh_port,
        })
    }
}

impl std::fmt::Display for JumpHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.user, self.host)?;
        if self.ssh_port != default_ssh_port() {
            write!(f, ":{}", self.ssh_port)?;
        }
        Ok(())
    }
}

impl SimpleSetup {
    /// Defaults for everything but the server address and user.
    pub fn new(host: &str, user: &str) -> Self {
        Self {
            host: host.to_owned(),
            ssh_port: default_ssh_port(),
            user: user.to_owned(),
            identity_file: None,
            auth: Auth::Key,
            remote_app_port: 8100,
            remote_sandbox_port: 8101,
            claude_science: "~/.local/bin/claude-science".to_owned(),
            data_dir: "~/.claude-science".to_owned(),
            jump: None,
        }
    }
}

/// Name of the jump server in a configuration written by the first-run setup.
const JUMP_SERVER_NAME: &str = "jump-server";

impl Config {
    /// A validated configuration with one target, as created by the first-run setup: direct,
    /// or through a jump server that signs in with the target's key.
    pub fn simple(setup: &SimpleSetup) -> Result<Self> {
        let host = setup.host.trim();
        let user = setup.user.trim();
        let server = Server {
            name: host.to_owned(),
            host: host.to_owned(),
            ssh_port: setup.ssh_port,
            user: None,
            identity_file: None,
            known_hosts: None,
        };
        let route = match &setup.jump {
            None => Route {
                name: "direct".to_owned(),
                kind: RouteType::Direct,
                jump_server: None,
                direct_cidrs: Vec::new(),
                fallback: None,
            },
            Some(_) => Route {
                name: "jump".to_owned(),
                kind: RouteType::Jump,
                jump_server: Some(JUMP_SERVER_NAME.to_owned()),
                direct_cidrs: Vec::new(),
                fallback: None,
            },
        };
        let jump_server = setup.jump.as_ref().map(|jump| Server {
            name: JUMP_SERVER_NAME.to_owned(),
            host: jump.host.clone(),
            ssh_port: jump.ssh_port,
            user: Some(jump.user.clone()),
            identity_file: setup.identity_file.clone(),
            known_hosts: None,
        });
        let target = Target {
            name: format!("{user}@{host}"),
            server: host.to_owned(),
            user: user.to_owned(),
            route: route.name.clone(),
            remote_app_port: setup.remote_app_port,
            remote_sandbox_port: setup.remote_sandbox_port,
            local_app_port: 0,
            local_sandbox_port: 0,
            data_dir: setup.data_dir.trim().to_owned(),
            claude_science: setup.claude_science.trim().to_owned(),
            identity_file: setup.identity_file.clone(),
            known_hosts: None,
            auth: setup.auth,
        };
        let config = Self {
            default_target: Some(target.name.clone()),
            browser: BrowserConfig::default(),
            servers: std::iter::once(server).chain(jump_server).collect(),
            routes: vec![route],
            targets: vec![target],
        };
        config.validate()?;
        Ok(config)
    }

    /// Adds the targets of `other` (a setup's [`Config::simple`]) with their servers and routes,
    /// keeping everything already here; returns the name of the last target added.
    ///
    /// A server or route equal to one already here (apart from its name) is reused; one whose
    /// name is taken by a different one is renamed (`name-2`, …). A target with a name already
    /// here replaces that target: setting up the same account again updates it.
    pub fn merge(&mut self, other: Self) -> Result<String> {
        let mut server_names = std::collections::HashMap::new();
        for mut server in other.servers {
            let old = server.name.clone();
            let name = if let Some(same) = self
                .servers
                .iter()
                .find(|s| same_but_name(*s, &server, |x: &mut Server| &mut x.name))
            {
                same.name.clone()
            } else {
                server.name = free_name(&old, |name| self.server_named(name).is_some());
                self.servers.push(server);
                self.servers
                    .last()
                    .map(|s| s.name.clone())
                    .unwrap_or_default()
            };
            server_names.insert(old, name);
        }
        let mut route_names = std::collections::HashMap::new();
        for mut route in other.routes {
            let old = route.name.clone();
            if let Some(jump) = route.jump_server.as_mut()
                && let Some(name) = server_names.get(jump)
            {
                jump.clone_from(name);
            }
            let name = if let Some(same) = self
                .routes
                .iter()
                .find(|r| same_but_name(*r, &route, |x: &mut Route| &mut x.name))
            {
                same.name.clone()
            } else {
                route.name = free_name(&old, |name| self.routes.iter().any(|r| r.name == name));
                let name = route.name.clone();
                self.routes.push(route);
                name
            };
            route_names.insert(old, name);
        }
        let mut added = None;
        for mut target in other.targets {
            if let Some(name) = server_names.get(&target.server) {
                target.server.clone_from(name);
            }
            if let Some(name) = route_names.get(&target.route) {
                target.route.clone_from(name);
            }
            added = Some(target.name.clone());
            match self.targets.iter_mut().find(|t| t.name == target.name) {
                Some(existing) => *existing = target,
                None => self.targets.push(target),
            }
        }
        if self.default_target.is_none() {
            self.default_target.clone_from(&added);
        }
        self.validate()?;
        Ok(added.unwrap_or_default())
    }

    /// Writes the configuration to `path`, creating its directory. An existing file is kept
    /// as `config.toml.bak`.
    pub fn save(&self, path: &Path) -> Result<()> {
        let write = |source| ConfigError::Write {
            path: path.to_owned(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(write)?;
        }
        if path.exists() {
            std::fs::copy(path, path.with_extension("toml.bak")).map_err(write)?;
        }
        let body = toml::to_string_pretty(self).map_err(ConfigError::Serialize)?;
        let text = format!(
            "# Claude Science Launcher configuration (created by the setup; see\n\
             # config.example.toml for routes via a jump server and more options).\n{body}"
        );
        std::fs::write(path, text).map_err(write)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        let config = toml::from_str::<Self>(&text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        validate_unique_names(self.servers.iter().map(|s| s.name.as_str()), "server")?;
        validate_unique_names(self.routes.iter().map(|r| r.name.as_str()), "route")?;
        validate_unique_names(self.targets.iter().map(|t| t.name.as_str()), "target")?;

        for server in &self.servers {
            if server.name.is_empty() || server.host.is_empty() {
                return Err(ConfigError::EmptyServer);
            }
            if server.ssh_port == 0 {
                return Err(ConfigError::ZeroSshPort {
                    server: server.name.clone(),
                });
            }
        }
        for route in &self.routes {
            self.validate_route(route)?;
        }
        for target in &self.targets {
            self.validate_target(target)?;
        }

        if let Some(default) = &self.default_target
            && self.targets.iter().all(|t| &t.name != default)
        {
            return Err(ConfigError::UnknownDefaultTarget {
                target: default.clone(),
            });
        }
        Ok(())
    }

    fn validate_route(&self, route: &Route) -> Result<()> {
        let name = || route.name.clone();
        if route.name.is_empty() {
            return Err(ConfigError::EmptyRouteName);
        }
        match route.kind {
            RouteType::Direct => {
                if route.jump_server.is_some()
                    || !route.direct_cidrs.is_empty()
                    || route.fallback.is_some()
                {
                    return Err(ConfigError::DirectRouteExtras { route: name() });
                }
            }
            RouteType::Jump => {
                let jump = route
                    .jump_server
                    .as_deref()
                    .ok_or_else(|| ConfigError::MissingJumpServer { route: name() })?;
                if self.servers.iter().all(|s| s.name != jump) {
                    return Err(ConfigError::UnknownJumpServer { route: name() });
                }
                if !route.direct_cidrs.is_empty() || route.fallback.is_some() {
                    return Err(ConfigError::JumpRouteExtras { route: name() });
                }
            }
            RouteType::Auto => {
                if route.direct_cidrs.is_empty() {
                    return Err(ConfigError::MissingDirectCidrs { route: name() });
                }
                parse_route_cidrs(route)?;
                let fallback = route
                    .fallback
                    .as_deref()
                    .ok_or_else(|| ConfigError::MissingFallback { route: name() })?;
                if fallback == route.name {
                    return Err(ConfigError::SelfFallback { route: name() });
                }
                if self.routes.iter().all(|r| r.name != fallback) {
                    return Err(ConfigError::UnknownFallback {
                        route: name(),
                        fallback: fallback.to_owned(),
                    });
                }
                if route.jump_server.is_some() {
                    return Err(ConfigError::AutoRouteJumpServer { route: name() });
                }
            }
        }
        Ok(())
    }

    fn validate_target(&self, target: &Target) -> Result<()> {
        let name = || target.name.clone();
        if [
            &target.name,
            &target.server,
            &target.user,
            &target.route,
            &target.data_dir,
            &target.claude_science,
        ]
        .iter()
        .any(|field| field.is_empty())
        {
            return Err(ConfigError::EmptyTargetField { target: name() });
        }
        if target.remote_app_port == 0 || target.remote_sandbox_port == 0 {
            return Err(ConfigError::ZeroRemotePort { target: name() });
        }
        if target.remote_app_port == target.remote_sandbox_port {
            return Err(ConfigError::SameRemotePorts { target: name() });
        }
        if target.local_app_port != 0
            && target.local_sandbox_port != 0
            && target.local_app_port == target.local_sandbox_port
        {
            return Err(ConfigError::SameLocalPorts { target: name() });
        }
        if self.servers.iter().all(|s| s.name != target.server) {
            return Err(ConfigError::UnknownServer {
                target: name(),
                server: target.server.clone(),
            });
        }
        if self.routes.iter().all(|r| r.name != target.route) {
            return Err(ConfigError::UnknownTargetRoute {
                target: name(),
                route: target.route.clone(),
            });
        }
        Ok(())
    }

    pub fn server_for<'a>(&'a self, target: &Target) -> Result<&'a Server> {
        self.server_named(&target.server)
            .ok_or_else(|| ConfigError::UnknownServer {
                target: target.name.clone(),
                server: target.server.clone(),
            })
    }

    pub fn server_named(&self, name: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.name == name)
    }

    pub fn route_for(&self, name: &str) -> Result<&Route> {
        self.routes
            .iter()
            .find(|route| route.name == name)
            .ok_or_else(|| ConfigError::UnknownRoute {
                route: name.to_owned(),
            })
    }

    pub fn resolve_route(&self, target: &Target, local_ips: &[IpAddr]) -> Result<ResolvedRoute> {
        self.resolve_route_name(&target.route, local_ips, &mut HashSet::new())
    }

    fn resolve_route_name<'a>(
        &'a self,
        name: &'a str,
        local_ips: &[IpAddr],
        visiting: &mut HashSet<&'a str>,
    ) -> Result<ResolvedRoute> {
        if !visiting.insert(name) {
            return Err(ConfigError::RouteCycle {
                route: name.to_owned(),
            });
        }

        let route = self.route_for(name)?;
        let result =
            match route.kind {
                RouteType::Direct => Ok(ResolvedRoute::Direct),
                RouteType::Jump => route
                    .jump_server
                    .clone()
                    .map(|jump_server| ResolvedRoute::Jump { jump_server })
                    .ok_or_else(|| ConfigError::MissingJumpServer {
                        route: route.name.clone(),
                    }),
                RouteType::Auto => {
                    let direct = local_ips.iter().any(|ip| {
                        route
                            .direct_cidrs
                            .iter()
                            .filter_map(|cidr| cidr.parse::<IpNet>().ok())
                            .any(|net| net.contains(ip))
                    });
                    if direct {
                        Ok(ResolvedRoute::Direct)
                    } else {
                        let fallback = route.fallback.as_deref().ok_or_else(|| {
                            ConfigError::MissingFallback {
                                route: route.name.clone(),
                            }
                        })?;
                        self.resolve_route_name(fallback, local_ips, visiting)
                    }
                }
            };

        visiting.remove(name);
        result
    }
}

fn validate_unique_names<'a>(
    names: impl Iterator<Item = &'a str>,
    kind: &'static str,
) -> Result<()> {
    let mut seen = HashSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(ConfigError::DuplicateName {
                kind,
                name: name.to_owned(),
            });
        }
    }
    Ok(())
}

fn parse_route_cidrs(route: &Route) -> Result<Vec<IpNet>> {
    route
        .direct_cidrs
        .iter()
        .map(|cidr| {
            cidr.parse::<IpNet>()
                .map_err(|source| ConfigError::InvalidCidr {
                    route: route.name.clone(),
                    cidr: cidr.clone(),
                    source,
                })
        })
        .collect()
}

/// Whether `a` and `b` are equal apart from the field `name` picks out.
fn same_but_name<T: Clone + PartialEq>(a: &T, b: &T, name: impl Fn(&mut T) -> &mut String) -> bool {
    let (mut a, mut b) = (a.clone(), b.clone());
    name(&mut a).clear();
    name(&mut b).clear();
    a == b
}

/// `base`, or `base-2`, `base-3`, … whichever is not `taken`.
fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    let mut n = 2;
    loop {
        let name = format!("{base}-{n}");
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

pub fn resolve_target<'a>(config: &'a Config, requested: Option<&str>) -> Result<&'a Target> {
    let name = requested
        .or(config.default_target.as_deref())
        .or_else(|| config.targets.first().map(|t| t.name.as_str()))
        .ok_or(ConfigError::NoTargets)?;

    config
        .targets
        .iter()
        .find(|target| target.name == name)
        .ok_or_else(|| ConfigError::UnknownTarget {
            target: name.to_owned(),
        })
}

pub fn resolve_config_path(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path);
    }
    let base = dirs::config_dir().ok_or(ConfigError::NoConfigDir)?;
    Ok(base.join("claude-science-launcher").join("config.toml"))
}

/// Expands a leading `~/` (or a lone `~`) to the local home directory.
pub(crate) fn expand_home(path: &Path) -> Result<PathBuf> {
    match path.strip_prefix("~") {
        Ok(rest) => Ok(dirs::home_dir().ok_or(ConfigError::NoHomeDir)?.join(rest)),
        Err(_) => Ok(path.to_owned()),
    }
}

pub fn resolve_identity_file(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return expand_home(path);
    }
    let ssh_dir = dirs::home_dir().ok_or(ConfigError::NoHomeDir)?.join(".ssh");
    ["id_ed25519", "id_ecdsa", "id_rsa"]
        .iter()
        .map(|name| ssh_dir.join(name))
        .find(|candidate| candidate.exists())
        .ok_or(ConfigError::NoIdentityFile)
}

/// The `known_hosts` file to verify against. It may not exist yet: the first trusted host
/// key creates it.
pub fn resolve_known_hosts(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return expand_home(path);
    }
    Ok(dirs::home_dir()
        .ok_or(ConfigError::NoHomeDir)?
        .join(".ssh")
        .join("known_hosts"))
}

/// Parses CIDR strings, skipping none: any invalid entry is an error.
pub fn parse_ip_cidrs(values: &[String]) -> std::result::Result<Vec<IpNet>, ipnet::AddrParseError> {
    values.iter().map(|value| value.parse()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    const BASE: &str = r#"
default_target = "lab/alice"

[[servers]]
name = "lab"
host = "203.0.113.10"

[[servers]]
name = "gate"
host = "198.51.100.10"
user = "root"

[[routes]]
name = "direct"
type = "direct"

[[routes]]
name = "via-gate"
type = "jump"
jump_server = "gate"

[[routes]]
name = "auto"
type = "auto"
direct_cidrs = ["203.0.113.0/24", "2001:db8::/32"]
fallback = "via-gate"

[[targets]]
name = "lab/alice"
server = "lab"
user = "alice"
route = "auto"
remote_app_port = 8100
remote_sandbox_port = 8101
data_dir = "/data"
claude_science = "/bin/claude-science"
"#;

    fn parse(text: &str) -> Config {
        toml::from_str(text).expect("test configuration is valid TOML")
    }

    fn valid() -> Config {
        let config = parse(BASE);
        config.validate().expect("base test configuration is valid");
        config
    }

    fn ip(value: &str) -> IpAddr {
        value.parse().expect("test IP address is valid")
    }

    fn target(config: &Config) -> &Target {
        &config.targets[0]
    }

    #[test]
    fn auto_route_is_direct_inside_a_direct_cidr() {
        let config = valid();
        let route = config.resolve_route(target(&config), &[ip("10.0.0.5"), ip("203.0.113.77")]);
        assert_eq!(route.ok(), Some(ResolvedRoute::Direct));
    }

    #[test]
    fn auto_route_matches_ipv6_cidrs() {
        let config = valid();
        let route = config.resolve_route(target(&config), &[ip("2001:db8::42")]);
        assert_eq!(route.ok(), Some(ResolvedRoute::Direct));
    }

    #[test]
    fn auto_route_falls_back_outside_direct_cidrs() {
        let config = valid();
        let route = config.resolve_route(target(&config), &[ip("192.168.1.20")]);
        assert_eq!(
            route.ok(),
            Some(ResolvedRoute::Jump {
                jump_server: "gate".to_owned()
            })
        );
    }

    #[test]
    fn fallback_cycle_passes_validation_but_fails_resolution() {
        let text = BASE.replace(
            "[[targets]]",
            "[[routes]]\nname = \"loop-a\"\ntype = \"auto\"\ndirect_cidrs = [\"10.99.0.0/16\"]\nfallback = \"loop-b\"\n\n\
             [[routes]]\nname = \"loop-b\"\ntype = \"auto\"\ndirect_cidrs = [\"10.98.0.0/16\"]\nfallback = \"loop-a\"\n\n[[targets]]",
        );
        let mut config = parse(&text);
        config.targets[0].route = "loop-a".to_owned();
        assert!(config.validate().is_ok());
        assert!(matches!(
            config.resolve_route(target(&config), &[ip("192.168.1.20")]),
            Err(ConfigError::RouteCycle { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_names() {
        let mut config = valid();
        config.servers.push(config.servers[0].clone());
        assert!(matches!(
            config.validate(),
            Err(ConfigError::DuplicateName { kind: "server", .. })
        ));
    }

    #[test]
    fn rejects_unknown_server_reference() {
        let mut config = valid();
        config.targets[0].server = "missing".to_owned();
        assert!(matches!(
            config.validate(),
            Err(ConfigError::UnknownServer { .. })
        ));
    }

    #[test]
    fn rejects_equal_remote_ports() {
        let mut config = valid();
        config.targets[0].remote_sandbox_port = config.targets[0].remote_app_port;
        assert!(matches!(
            config.validate(),
            Err(ConfigError::SameRemotePorts { .. })
        ));
    }

    #[test]
    fn rejects_invalid_cidr() {
        let mut config = valid();
        config.routes[2].direct_cidrs = vec!["203.0.113.0/99".to_owned()];
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidCidr { .. })
        ));
    }

    #[test]
    fn resolves_default_then_first_target() {
        let config = valid();
        assert_eq!(
            resolve_target(&config, None).ok().map(|t| t.name.as_str()),
            Some("lab/alice")
        );
        assert!(resolve_target(&config, Some("missing")).is_err());
    }

    #[test]
    fn simple_setup_round_trips_through_toml() {
        let dir = std::env::temp_dir().join(format!("csl-config-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut setup = SimpleSetup::new(" lab.example.org ", "alice");
        setup.identity_file = Some(PathBuf::from("/home/alice/.ssh/id_work"));
        let config = Config::simple(&setup).unwrap();
        config.save(&path).unwrap();

        let loaded = Config::load(&path).unwrap();
        assert_eq!(
            loaded.default_target.as_deref(),
            Some("alice@lab.example.org")
        );
        let target = &loaded.targets[0];
        assert_eq!(target.server, "lab.example.org");
        assert_eq!(target.route, "direct");
        assert_eq!(target.claude_science, "~/.local/bin/claude-science");
        assert_eq!(
            target.identity_file.as_deref(),
            Some(Path::new("/home/alice/.ssh/id_work"))
        );

        // Saving again keeps the previous file as a backup.
        config.save(&path).unwrap();
        assert!(dir.join("config.toml.bak").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_paths_expand_a_leading_tilde() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(
            resolve_identity_file(Some(Path::new("~/.ssh/id_work"))).unwrap(),
            home.join(".ssh/id_work")
        );
        assert_eq!(
            resolve_known_hosts(Some(Path::new("/etc/ssh/known"))).unwrap(),
            PathBuf::from("/etc/ssh/known")
        );
        assert_eq!(
            resolve_known_hosts(Some(Path::new("~notme/x"))).unwrap(),
            PathBuf::from("~notme/x"),
            "only the current user's ~ is expanded"
        );
    }

    #[test]
    fn jump_hosts_parse_and_print() {
        let jump: JumpHost = " root@192.0.2.10 ".parse().unwrap();
        assert_eq!(
            jump,
            JumpHost {
                user: "root".to_owned(),
                host: "192.0.2.10".to_owned(),
                ssh_port: 22,
            }
        );
        assert_eq!(jump.to_string(), "root@192.0.2.10");
        let jump: JumpHost = "gate@bastion.example.org:2222".parse().unwrap();
        assert_eq!(jump.ssh_port, 2222);
        assert_eq!(jump.to_string(), "gate@bastion.example.org:2222");
        let jump: JumpHost = "u@2001:db8::1".parse().unwrap();
        assert_eq!((jump.host.as_str(), jump.ssh_port), ("2001:db8::1", 22));
        for bad in [
            "",
            "host",
            "@host",
            "user@",
            "user@host:0",
            "user@host:x",
            "a b@host",
            "u@h@x",
        ] {
            assert!(bad.parse::<JumpHost>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn adding_a_server_keeps_the_others_and_reuses_equal_parts() {
        let mut config = Config::simple(&SimpleSetup::new("lab", "alice")).unwrap();
        let mut second = SimpleSetup::new("compute", "alice");
        second.remote_app_port = 38006;
        let added = config.merge(Config::simple(&second).unwrap()).unwrap();
        assert_eq!(added, "alice@compute");
        assert_eq!(config.targets.len(), 2);
        assert_eq!(config.default_target.as_deref(), Some("alice@lab"));
        // Both go direct: the one "direct" route is shared.
        assert_eq!(config.routes.len(), 1);
        let target = resolve_target(&config, Some("alice@compute")).unwrap();
        assert_eq!(config.server_for(target).unwrap().host, "compute");
        assert_eq!(target.remote_app_port, 38006);

        // The same account again replaces its target instead of adding one.
        second.remote_app_port = 38010;
        config.merge(Config::simple(&second).unwrap()).unwrap();
        assert_eq!(config.targets.len(), 2);
        let target = resolve_target(&config, Some("alice@compute")).unwrap();
        assert_eq!(target.remote_app_port, 38010);
    }

    #[test]
    fn adding_a_server_renames_what_clashes() {
        let mut first = SimpleSetup::new("lab", "alice");
        first.jump = Some("gate@bastion".parse().unwrap());
        let mut config = Config::simple(&first).unwrap();
        let mut second = SimpleSetup::new("compute", "alice");
        second.jump = Some("gate@other-bastion".parse().unwrap());
        config.merge(Config::simple(&second).unwrap()).unwrap();
        // Two different jump servers under the setup's one name: the new one is renamed, and
        // its route ("jump", also taken by a different route) follows.
        let target = resolve_target(&config, Some("alice@compute")).unwrap();
        let route = config.route_for(&target.route).unwrap();
        assert_eq!(route.name, "jump-2");
        let jump = config
            .server_named(route.jump_server.as_deref().unwrap())
            .unwrap();
        assert_eq!(jump.name, "jump-server-2");
        assert_eq!(jump.host, "other-bastion");
        let first_target = resolve_target(&config, Some("alice@lab")).unwrap();
        let first_route = config.route_for(&first_target.route).unwrap();
        assert_eq!(first_route.jump_server.as_deref(), Some("jump-server"));
    }

    #[test]
    fn simple_setup_with_a_jump_server_routes_through_it() {
        let mut setup = SimpleSetup::new("lab.example.org", "alice");
        setup.identity_file = Some(PathBuf::from("/home/alice/.ssh/id_ed25519_claude_science"));
        setup.jump = Some("root@192.0.2.10".parse().unwrap());
        let config = Config::simple(&setup).unwrap();
        let target = &config.targets[0];
        assert_eq!(
            config.resolve_route(target, &[]).unwrap(),
            ResolvedRoute::Jump {
                jump_server: JUMP_SERVER_NAME.to_owned()
            }
        );
        let jump = config.server_named(JUMP_SERVER_NAME).unwrap();
        assert_eq!(
            (jump.host.as_str(), jump.user.as_deref()),
            ("192.0.2.10", Some("root"))
        );
        assert_eq!(
            jump.identity_file, setup.identity_file,
            "same key as the target"
        );
    }

    #[test]
    fn simple_setup_is_validated() {
        let mut setup = SimpleSetup::new("host", "");
        assert!(Config::simple(&setup).is_err(), "empty user");
        setup.user = "u".to_owned();
        setup.remote_sandbox_port = setup.remote_app_port;
        assert!(Config::simple(&setup).is_err(), "same ports");
    }
}
