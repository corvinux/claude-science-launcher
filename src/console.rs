//! Console handling for the single GUI + CLI binary.
//!
//! On Windows the binary uses the GUI subsystem (see `windows_subsystem` in `main.rs`), so a
//! double-click opens no console window. CLI commands still print to the terminal they were
//! started from because the process attaches to its parent's console. Elsewhere this is a no-op.

/// Attaches to the console of the parent process (the terminal), if there is one.
#[cfg(windows)]
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

    // SAFETY: AttachConsole takes a plain process id and has no memory-safety preconditions.
    // It fails when the parent has no console (Explorer, the GUI spawning its worker); that is
    // expected and leaves the process and its standard handles unchanged.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
pub fn attach_parent_console() {}

/// Starts a console helper program (e.g. `taskkill`) without flashing a console window, which
/// Windows would otherwise create because the GUI process has no console of its own.
#[cfg(windows)]
pub fn hide_window(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    command.creation_flags(CREATE_NO_WINDOW)
}
