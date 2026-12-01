//! One GUI per user: a second start shows the running launcher's window and exits.
//!
//! The running GUI holds an OS lock on `gui.lock` (released by the OS when the process ends, so
//! it never goes stale) and listens on a loopback port for an activation request. The port and
//! a random token are in a separate `gui.endpoint` file, because on Windows a locked file cannot
//! be read by another process. Only the GUI takes part: workers and CLI commands run freely.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LOCK_FILE: &str = "gui.lock";
const ENDPOINT_FILE: &str = "gui.endpoint";
const SHOW: &str = "show";

#[derive(Debug, thiserror::Error)]
pub enum InstanceError {
    #[error("cannot use the instance lock in {}", dir.display())]
    Lock {
        dir: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the launcher is already running, but could not be asked to show its window")]
    Signal(#[source] std::io::Error),
    #[error("cannot create a random token")]
    Random(#[from] getrandom::Error),
}

/// The outcome of [`acquire`].
#[derive(Debug)]
pub enum Acquired {
    /// This process is the only GUI.
    Primary(Instance),
    /// Another GUI runs and was asked to show itself.
    Secondary,
}

/// Held by the running GUI; dropping it releases the lock.
#[derive(Debug)]
pub struct Instance {
    lock: File,
    listener: TcpListener,
    token: String,
}

/// The per-user directory for the lock (not the config directory: it may be shared or synced).
pub fn default_dir() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()
            .or_else(dirs::data_dir)?
            .join("claude-science-launcher"),
    )
}

/// Becomes the GUI instance, or asks the running one to show its window.
pub fn acquire(dir: &Path) -> Result<Acquired, InstanceError> {
    let lock_error = |source| InstanceError::Lock {
        dir: dir.to_owned(),
        source,
    };
    std::fs::create_dir_all(dir).map_err(lock_error)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))
        .map_err(lock_error)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            signal_running(dir).map_err(InstanceError::Signal)?;
            return Ok(Acquired::Secondary);
        }
        Err(TryLockError::Error(err)) => return Err(lock_error(err)),
    }

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(lock_error)?;
    let token = random_token()?;
    let port = listener.local_addr().map_err(lock_error)?.port();
    write_private(&dir.join(ENDPOINT_FILE), &format!("{port} {token}\n")).map_err(lock_error)?;
    Ok(Acquired::Primary(Instance {
        lock,
        listener,
        token,
    }))
}

impl Instance {
    /// Calls `on_show` (from a background thread) whenever another start asks for the window.
    /// The thread lives as long as the process; the instance (and its lock) moves into it.
    pub fn listen(self, on_show: impl Fn() + Send + 'static) {
        let Self {
            lock,
            listener,
            token,
        } = self;
        std::thread::spawn(move || {
            // Owned by the thread: a closure would otherwise capture only the fields it uses
            // and drop (unlock) the file right here.
            let _lock = lock;
            for stream in listener.incoming().flatten() {
                if read_request(&stream, &token) {
                    on_show();
                }
            }
        });
    }
}

fn read_request(stream: &TcpStream, token: &str) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    // A request is one short line; the limit stops a peer from making us buffer without bound.
    let mut reader = BufReader::new(std::io::Read::take(stream, 256));
    if reader.read_line(&mut line).is_err() {
        return false;
    }
    line.trim_end() == format!("{token} {SHOW}")
}

fn signal_running(dir: &Path) -> std::io::Result<()> {
    let invalid =
        |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_owned());
    // The running GUI writes the endpoint right after taking the lock; give a start that is
    // racing it a moment.
    let mut endpoint = None;
    for _ in 0..20 {
        if let Ok(text) = std::fs::read_to_string(dir.join(ENDPOINT_FILE))
            && let Some((port, token)) = text.trim().split_once(' ')
        {
            endpoint = Some((port.to_owned(), token.to_owned()));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let (port, token) = endpoint.ok_or_else(|| invalid("no endpoint file"))?;
    let port: u16 = port.parse().map_err(|_| invalid("bad port"))?;
    allow_foreground();
    let mut stream =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(2))?;
    stream.write_all(format!("{token} {SHOW}\n").as_bytes())
}

fn random_token() -> Result<String, getrandom::Error> {
    use std::fmt::Write as _;
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(32), |mut text, byte| {
            let _ = write!(text, "{byte:02x}"); // writing to a String cannot fail
            text
        }))
}

/// Writes `text` readable only by the user (the token stops other local users from poking
/// the window; on Windows the profile directory is already private).
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

/// Windows only lets the foreground process hand focus on; the running GUI is in the
/// background, so this start allows it to raise its window.
#[cfg(windows)]
fn allow_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // SAFETY: a plain Win32 call without pointers; failure only means the window flashes in
    // the taskbar instead of coming to the front.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(not(windows))]
fn allow_foreground() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn second_start_signals_the_first() {
        let dir = std::env::temp_dir().join(format!("csl-instance-{}", std::process::id()));
        let Acquired::Primary(first) = acquire(&dir).unwrap() else {
            panic!("the first start must own the lock");
        };
        let (tx, rx) = mpsc::channel();
        first.listen(move || {
            let _ = tx.send(());
        });
        assert!(matches!(acquire(&dir).unwrap(), Acquired::Secondary));
        rx.recv_timeout(Duration::from_secs(5))
            .expect("the running instance was asked to show itself");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_token_is_ignored() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client.write_all(b"wrong show\n").unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(!read_request(&server, "right"));

        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client.write_all(b"right show\n").unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(read_request(&server, "right"));
    }
}
