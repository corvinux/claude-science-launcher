#[cfg(target_os = "linux")]
mod platform {
    use anyhow::{Context, Result};
    use niri_ipc::{Action, Request, Response, WorkspaceReferenceArg, socket::Socket};

    use crate::APP_ID;

    pub fn available() -> bool {
        std::env::var_os(niri_ipc::socket::SOCKET_PATH_ENV).is_some()
    }

    pub fn try_hide() -> Result<bool> {
        if !available() {
            return Ok(false);
        }

        let mut socket = Socket::connect().context("could not connect to Niri IPC socket")?;
        let windows = get_windows(&mut socket)?;
        let launcher = windows
            .iter()
            .find(|window| window.app_id.as_deref() == Some(APP_ID) && window.is_focused)
            .cloned()
            .or_else(|| {
                windows
                    .into_iter()
                    .find(|window| window.app_id.as_deref() == Some(APP_ID))
            })
            .context("Claude Science Launcher window not found in Niri")?;

        let workspaces = get_workspaces(&mut socket)?;
        let focused = workspaces
            .iter()
            .find(|workspace| workspace.is_focused)
            .context("Niri has no focused workspace")?;

        // Niri has no generic hide-window primitive. A workspace index beyond
        // the current set resolves to the bottommost empty workspace. Keeping
        // focus=false leaves the current workspace visible while the launcher
        // process, tray icon, and SSH tunnel remain alive.
        let hidden_index = workspaces
            .iter()
            .filter(|workspace| workspace.output == focused.output)
            .map(|workspace| workspace.idx)
            .max()
            .map_or(1, |idx| idx.saturating_add(1).max(1));

        send_action(
            &mut socket,
            Action::MoveWindowToWorkspace {
                window_id: Some(launcher.id),
                reference: WorkspaceReferenceArg::Index(hidden_index),
                focus: false,
            },
        )?;

        Ok(true)
    }

    pub fn try_show() -> Result<bool> {
        if !available() {
            return Ok(false);
        }

        let mut socket = Socket::connect().context("could not connect to Niri IPC socket")?;
        let windows = get_windows(&mut socket)?;
        let launcher = windows
            .into_iter()
            .find(|window| window.app_id.as_deref() == Some(APP_ID))
            .context("Claude Science Launcher window not found in Niri")?;
        let workspaces = get_workspaces(&mut socket)?;
        let focused = workspaces
            .iter()
            .find(|workspace| workspace.is_focused)
            .context("Niri has no focused workspace")?;

        send_action(
            &mut socket,
            Action::MoveWindowToWorkspace {
                window_id: Some(launcher.id),
                reference: WorkspaceReferenceArg::Index(focused.idx),
                focus: true,
            },
        )?;
        send_action(&mut socket, Action::FocusWindow { id: launcher.id })?;

        Ok(true)
    }

    pub fn try_focus_window_by_pid(pid: u32, title_hint: &str) -> Result<bool> {
        if !available() {
            return Ok(false);
        }

        let mut socket = Socket::connect().context("could not connect to Niri IPC socket")?;
        let windows = get_windows(&mut socket)?;
        let title_hint = title_hint.to_ascii_lowercase();
        // Niri reports PIDs as i32; a PID that does not fit cannot be one of its windows.
        let Ok(pid) = i32::try_from(pid) else {
            return Ok(false);
        };

        let window = windows
            .iter()
            .find(|window| {
                window.pid == Some(pid)
                    && window
                        .title
                        .as_deref()
                        .is_some_and(|title| title.to_ascii_lowercase().contains(&title_hint))
            })
            .or_else(|| windows.iter().find(|window| window.pid == Some(pid)))
            .or_else(|| {
                windows.iter().find(|window| {
                    window
                        .title
                        .as_deref()
                        .is_some_and(|title| title.to_ascii_lowercase().contains(&title_hint))
                })
            });

        let Some(window) = window else {
            return Ok(false);
        };

        send_action(&mut socket, Action::FocusWindow { id: window.id })?;
        Ok(true)
    }

    /// Focuses a window of another application, e.g. the default browser after it opened a tab.
    ///
    /// Candidates are windows with `app_id` (when given) other than the launcher and the
    /// `exclude_pid` process. With `require_title`, only a window whose title contains
    /// `title_hint` counts; otherwise the most recently focused candidate is used.
    pub fn try_focus_app_window(
        app_id: Option<&str>,
        title_hint: &str,
        exclude_pid: Option<u32>,
        require_title: bool,
    ) -> Result<bool> {
        if !available() {
            return Ok(false);
        }

        let mut socket = Socket::connect().context("could not connect to Niri IPC socket")?;
        let windows = get_windows(&mut socket)?;
        let exclude_pid = exclude_pid.and_then(|pid| i32::try_from(pid).ok());
        let title_hint = title_hint.to_ascii_lowercase();
        let candidates = windows.iter().filter(|window| {
            let id = window.app_id.as_deref().unwrap_or_default();
            id != APP_ID
                && (exclude_pid.is_none() || window.pid != exclude_pid)
                && app_id.is_none_or(|wanted| id.eq_ignore_ascii_case(wanted))
        });
        let titled = |window: &&niri_ipc::Window| {
            window
                .title
                .as_deref()
                .is_some_and(|title| title.to_ascii_lowercase().contains(&title_hint))
        };
        let recency = |window: &&niri_ipc::Window| {
            window
                .focus_timestamp
                .map(|stamp| (stamp.secs, stamp.nanos))
        };
        let window = if require_title {
            candidates.filter(titled).max_by_key(recency)
        } else {
            candidates.max_by_key(recency)
        };

        let Some(window) = window else {
            return Ok(false);
        };
        send_action(&mut socket, Action::FocusWindow { id: window.id })?;
        Ok(true)
    }

    fn get_windows(socket: &mut Socket) -> Result<Vec<niri_ipc::Window>> {
        match socket.send(Request::Windows)? {
            Ok(Response::Windows(windows)) => Ok(windows),
            Ok(other) => Err(anyhow::anyhow!(
                "unexpected Niri response to Windows: {other:?}"
            )),
            Err(message) => Err(anyhow::anyhow!("Niri rejected Windows request: {message}")),
        }
    }

    fn get_workspaces(socket: &mut Socket) -> Result<Vec<niri_ipc::Workspace>> {
        match socket.send(Request::Workspaces)? {
            Ok(Response::Workspaces(workspaces)) => Ok(workspaces),
            Ok(other) => Err(anyhow::anyhow!(
                "unexpected Niri response to Workspaces: {other:?}"
            )),
            Err(message) => Err(anyhow::anyhow!(
                "Niri rejected Workspaces request: {message}"
            )),
        }
    }

    fn send_action(socket: &mut Socket, action: Action) -> Result<()> {
        match socket.send(Request::Action(action))? {
            Ok(Response::Handled) => Ok(()),
            Ok(other) => Err(anyhow::anyhow!(
                "unexpected Niri action response: {other:?}"
            )),
            Err(message) => Err(anyhow::anyhow!("Niri rejected action: {message}")),
        }
    }
}

/// Niri only exists on Linux: elsewhere the launcher falls back to plain viewport commands.
#[cfg(not(target_os = "linux"))]
#[allow(
    clippy::unnecessary_wraps,
    reason = "must match the fallible Linux signatures used by the GUI"
)]
mod platform {
    use anyhow::Result;

    pub fn try_hide() -> Result<bool> {
        Ok(false)
    }

    pub fn try_show() -> Result<bool> {
        Ok(false)
    }
}

#[cfg(target_os = "linux")]
pub use platform::{available, try_focus_app_window, try_focus_window_by_pid};
pub use platform::{try_hide, try_show};
