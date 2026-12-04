use crate::config::BrowserMode;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserKind {
    Chromium,
    Firefox,
}

#[derive(Debug)]
pub struct BrowserSession {
    mode: BrowserMode,
    preferred_executable: Option<PathBuf>,
    child: Option<Child>,
    executable: Option<PathBuf>,
    kind: Option<BrowserKind>,
    profile_dir: Option<PathBuf>,
    /// Last usable Claude Science app URL (origin, without the one-time nonce).
    app_url: Option<String>,
}

impl BrowserSession {
    pub fn new(mode: BrowserMode, preferred_executable: Option<PathBuf>) -> Self {
        // Android cannot start or own another app's process: always hand the URL to the system.
        let mode = if cfg!(target_os = "android") {
            BrowserMode::Default
        } else {
            mode
        };
        Self {
            mode,
            preferred_executable,
            child: None,
            executable: None,
            kind: None,
            profile_dir: None,
            app_url: None,
        }
    }

    /// Process ID of the running managed browser, if any.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn mode(&self) -> BrowserMode {
        self.mode
    }

    pub fn executable(&self) -> Option<&Path> {
        self.executable.as_deref()
    }

    pub fn open_or_focus(&mut self, url: &str, target_name: &str) -> Result<()> {
        let app_url = claude_science_app_url(url)?;
        self.app_url = Some(app_url);

        match self.mode {
            BrowserMode::Default => {
                webbrowser::open(url).context("failed to open the default web browser")?;
                Ok(())
            }
            BrowserMode::Managed => self.open_managed(url, target_name),
        }
    }

    pub fn open_current_or_focus(&mut self, target_name: &str) -> Result<()> {
        let app_url = self
            .app_url
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Claude Science URL is not available"))?;
        self.open_managed_or_default(&app_url, target_name)
    }

    fn open_managed_or_default(&mut self, app_url: &str, target_name: &str) -> Result<()> {
        match self.mode {
            BrowserMode::Default => {
                webbrowser::open(app_url).context("failed to open the default web browser")?;
                Ok(())
            }
            BrowserMode::Managed => self.open_managed(app_url, target_name),
        }
    }

    pub fn is_open(&mut self) -> Result<bool> {
        let Some(child) = self.child.as_mut() else {
            return Ok(false);
        };
        match child.try_wait() {
            Ok(Some(_)) => {
                // Keep the managed profile and app URL for the rest of the
                // active SSH connection so `Open Claude Science` can restart
                // the browser without reusing the one-time login URL.
                self.child = None;
                Ok(false)
            }
            Ok(None) => Ok(true),
            Err(err) => Err(err).context("failed to inspect managed browser process"),
        }
    }

    pub fn close(&mut self) -> Result<()> {
        let Some(mut child) = self.child.take() else {
            self.reset_session();
            return Ok(());
        };

        if child.try_wait()?.is_none() {
            terminate_process_tree(&mut child).context("failed to close managed browser")?;
        }

        self.reset_session();
        Ok(())
    }

    fn reset_session(&mut self) {
        self.app_url = None;
        self.executable = None;
        self.kind = None;
        self.cleanup_profile();
    }

    fn cleanup_profile(&mut self) {
        let Some(profile) = self.profile_dir.take() else {
            return;
        };
        if let Err(err) = std::fs::remove_dir_all(&profile)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!(
                "failed to clean managed browser profile {}: {err}",
                profile.display()
            );
        }
    }

    fn open_managed(&mut self, url: &str, target_name: &str) -> Result<()> {
        if self.is_open()? {
            // Never spawn a second browser when the managed process is alive.
            // Focus the existing window through the compositor/window manager.
            let pid = self.child.as_ref().map(Child::id).unwrap_or_default();
            focus_existing(pid)
                .context("managed browser is running, but its window could not be focused")?;
            return Ok(());
        }

        // A user-closed managed browser leaves its isolated profile alive
        // until Disconnect/Quit. Re-open the normal app URL in that profile,
        // never the one-time login URL.
        if let (Some(executable), Some(profile), Some(kind)) =
            (self.executable.clone(), self.profile_dir.clone(), self.kind)
        {
            let child = spawn_managed(kind, &executable, &profile, url)?;
            self.child = Some(child);
            return Ok(());
        }

        let (kind, executable) = find_browser(self.preferred_executable.as_deref())?;
        let profile = managed_profile_dir(target_name)?;
        std::fs::create_dir_all(&profile)
            .with_context(|| format!("failed creating browser profile {}", profile.display()))?;

        let child = spawn_managed(kind, &executable, &profile, url)?;
        self.child = Some(child);
        self.executable = Some(executable);
        self.kind = Some(kind);
        self.profile_dir = Some(profile);
        Ok(())
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn claude_science_app_url(value: &str) -> Result<String> {
    let url = url::Url::parse(value).context("Claude Science URL is not valid URL syntax")?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("Claude Science URL has no host"))?;
    let port = url.port_or_known_default();
    let mut app = url.clone();
    app.set_query(None);
    app.set_fragment(None);
    app.set_path("/");
    if host != "localhost" && host != "127.0.0.1" && host != "::1" {
        bail!("Claude Science URL must target localhost, got {host}");
    }
    if port.is_none() {
        bail!("Claude Science URL has no port");
    }
    Ok(app.to_string())
}

fn managed_profile_dir(target_name: &str) -> Result<PathBuf> {
    let base = dirs::data_local_dir()
        .or_else(dirs::data_dir)
        .or_else(dirs::home_dir)
        .ok_or_else(|| anyhow::anyhow!("cannot determine a local data directory"))?;

    let safe_name = target_name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c,
            _ => '_',
        })
        .collect::<String>();
    let safe_name = if safe_name.is_empty() {
        "default"
    } else {
        safe_name.as_str()
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let session_name = format!("{}-{}-{}", safe_name, std::process::id(), nonce);

    Ok(base
        .join("claude-science-launcher")
        .join("browser-sessions")
        .join(session_name))
}

fn find_browser(preferred: Option<&Path>) -> Result<(BrowserKind, PathBuf)> {
    if let Some(path) = preferred {
        let resolved = resolve_executable(path).ok_or_else(|| {
            anyhow::anyhow!(
                "configured managed browser executable was not found: {}",
                path.display()
            )
        })?;
        return classify_browser(resolved);
    }

    if let Some(value) = std::env::var_os("CLAUDE_SCIENCE_LAUNCHER_BROWSER") {
        let path = PathBuf::from(value);
        let resolved = resolve_executable(&path).ok_or_else(|| {
            anyhow::anyhow!(
                "CLAUDE_SCIENCE_LAUNCHER_BROWSER was not found: {}",
                path.display()
            )
        })?;
        return classify_browser(resolved);
    }

    for candidate in browser_candidates() {
        if let Some(path) = resolve_executable(&candidate)
            && let Ok(result) = classify_browser(path)
        {
            return Ok(result);
        }
    }

    bail!(
        "no supported managed browser found; install Firefox/Firefox Developer Edition, Chromium, Google Chrome, Microsoft Edge, or Brave, or set CLAUDE_SCIENCE_LAUNCHER_BROWSER"
    )
}

fn classify_browser(path: PathBuf) -> Result<(BrowserKind, PathBuf)> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .or_else(|| path.file_name().and_then(|s| s.to_str()))
        .unwrap_or_default()
        .to_ascii_lowercase();

    if name.contains("firefox") {
        return Ok((BrowserKind::Firefox, path));
    }

    if name.contains("chrome")
        || name.contains("chromium")
        || name.contains("edge")
        || name.contains("brave")
    {
        return Ok((BrowserKind::Chromium, path));
    }

    bail!("unsupported managed browser executable: {}", path.display())
}

fn browser_candidates() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let hint = linux_default_browser_hint().unwrap_or_default();
        let firefox_first = hint.contains("firefox");
        let chromium_first = hint.contains("chromium");
        let chrome_first = hint.contains("chrome");
        let edge_first = hint.contains("edge");
        let brave_first = hint.contains("brave");

        let mut names = Vec::new();
        let mut push_unique = |name: &str| {
            if !names.iter().any(|existing: &String| existing == name) {
                names.push(name.to_owned());
            }
        };

        if firefox_first {
            for name in [
                "firefox-devedition",
                "firefox-developer-edition",
                "firefoxdeveloperedition",
                "firefox",
            ] {
                push_unique(name);
            }
        } else if chromium_first {
            for name in ["chromium", "chromium-browser"] {
                push_unique(name);
            }
        } else if chrome_first {
            for name in ["google-chrome-stable", "google-chrome"] {
                push_unique(name);
            }
        } else if edge_first {
            for name in ["microsoft-edge-stable", "microsoft-edge"] {
                push_unique(name);
            }
        } else if brave_first {
            push_unique("brave-browser");
        }

        for name in [
            "firefox-devedition",
            "firefox-developer-edition",
            "firefoxdeveloperedition",
            "firefox",
            "google-chrome-stable",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "microsoft-edge-stable",
            "brave-browser",
        ] {
            push_unique(name);
        }

        return names.into_iter().map(PathBuf::from).collect();
    }

    #[cfg(target_os = "macos")]
    {
        return [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Firefox.app/Contents/MacOS/firefox",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
    }

    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        for env in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(env) {
                let root = PathBuf::from(root);
                candidates.extend([
                    root.join("Google/Chrome/Application/chrome.exe"),
                    root.join("Microsoft/Edge/Application/msedge.exe"),
                    root.join("BraveSoftware/Brave-Browser/Application/brave.exe"),
                    root.join("Mozilla Firefox/firefox.exe"),
                    root.join("Chromium/Application/chrome.exe"),
                ]);
            }
        }
        candidates.extend(
            ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"]
                .into_iter()
                .map(PathBuf::from),
        );
        return candidates;
    }

    #[allow(unreachable_code)]
    Vec::new()
}

fn resolve_executable(path: &Path) -> Option<PathBuf> {
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    find_in_path(path)
}

#[cfg(target_os = "linux")]
fn linux_default_browser_hint() -> Option<String> {
    let probes = [
        ("xdg-settings", vec!["get", "default-web-browser"]),
        (
            "xdg-mime",
            vec!["query", "default", "x-scheme-handler/http"],
        ),
    ];

    for (program, args) in probes {
        let Ok(output) = Command::new(program).args(args).output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let hint = String::from_utf8_lossy(&output.stdout)
            .trim()
            .to_ascii_lowercase();
        if !hint.is_empty() {
            return Some(hint);
        }
    }
    None
}

fn find_in_path(name: &Path) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn spawn_managed(kind: BrowserKind, executable: &Path, profile: &Path, url: &str) -> Result<Child> {
    let mut command = Command::new(executable);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    match kind {
        BrowserKind::Chromium => {
            command
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg("--new-window")
                .arg(url);
        }
        BrowserKind::Firefox => {
            command
                .arg("-no-remote")
                .arg("-profile")
                .arg(profile)
                .arg("-new-window")
                .arg(url);
        }
    }

    configure_process_group(&mut command);
    command
        .spawn()
        .with_context(|| format!("failed to start managed browser {}", executable.display()))
}

/// Brings the default browser's window forward after `webbrowser::open` added a tab to it.
///
/// On Niri, a tab opened from another program does not raise the browser window (no activation
/// token is passed), so the window is found over IPC: first by a title containing
/// `title_hint` once the page has loaded, otherwise the browser's most recently used window.
/// `exclude_pid` keeps the managed browser out. Blocks for up to a few seconds; call it from
/// a background thread. Elsewhere the platform already raises the browser, so this does nothing.
#[cfg_attr(
    not(target_os = "linux"),
    allow(clippy::unnecessary_wraps, reason = "only Linux (Niri) can fail")
)]
pub fn focus_default_browser(title_hint: &str, exclude_pid: Option<u32>) -> Result<bool> {
    #[cfg(target_os = "linux")]
    {
        const ATTEMPTS: u32 = 20;
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

        if !crate::niri::available() {
            return Ok(false);
        }
        let app_id = default_browser_app_id();
        for _ in 0..ATTEMPTS {
            if crate::niri::try_focus_app_window(app_id.as_deref(), title_hint, exclude_pid, true)?
            {
                return Ok(true);
            }
            std::thread::sleep(PAUSE);
        }
        // Without a known app ID, "any recent window" could be anything: give up instead.
        match app_id {
            Some(app_id) => {
                crate::niri::try_focus_app_window(Some(&app_id), title_hint, exclude_pid, false)
            }
            None => Ok(false),
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title_hint, exclude_pid);
        Ok(false)
    }
}

/// Wayland app ID of the default browser, from its desktop file name (`firefox.desktop` →
/// `firefox`), which is what Firefox and Chromium-based browsers use as app ID.
#[cfg(target_os = "linux")]
fn default_browser_app_id() -> Option<String> {
    let output = Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let desktop = String::from_utf8(output.stdout).ok()?;
    let app_id = desktop.trim().strip_suffix(".desktop")?;
    (!app_id.is_empty()).then(|| app_id.to_owned())
}

fn focus_existing(pid: u32) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        if crate::niri::try_focus_window_by_pid(pid, "Claude Science")? {
            return Ok(());
        }

        bail!("managed browser window could not be found in Niri")
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        bail!("focusing an existing managed browser window is not supported on this platform yet")
    }
}

/// Starts the browser in its own process group so the whole tree can be terminated together.
#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    unsafe {
        command.pre_exec(|| {
            if libc::setpgid(0, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(not(unix))]
fn configure_process_group(_command: &mut Command) {}

#[cfg(unix)]
fn terminate_process_tree(child: &mut Child) -> Result<()> {
    use std::thread;
    use std::time::Duration;

    let pid = child.id() as libc::pid_t;
    unsafe {
        libc::kill(-pid, libc::SIGTERM);
    }

    for _ in 0..20 {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }

    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    let _ = child.wait();
    Ok(())
}

#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same signature as the other platforms' terminate_process_tree"
)]
fn terminate_process_tree(child: &mut Child) -> Result<()> {
    let pid = child.id().to_string();
    let _ = child.kill();
    let _ = crate::console::hide_window(&mut Command::new("taskkill"))
        .args(["/PID", &pid, "/T", "/F"])
        .status();
    let _ = child.wait();
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn terminate_process_tree(child: &mut Child) -> Result<()> {
    child
        .kill()
        .context("failed to terminate browser process")?;
    let _ = child.wait();
    Ok(())
}
