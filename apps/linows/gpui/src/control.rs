//! The control socket: a Unix socket on Linux and Windows, in a directory
//! only the user can write to. No other account can connect to it, or leave
//! a socket of its own there for a second launch to talk to.

use std::io::Write;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const SOCKET_NAME: &str = "lookapp.sock";
/// A second instance beside the real one (tools/pace.sh) answers on its own
/// socket so the two do not trade commands.
const SOCKET_ENV: &str = "LOOK_CONTROL_SOCKET";
#[cfg(unix)]
const RUNTIME_DIR_ENV: &str = "XDG_RUNTIME_DIR";
/// The owner alone, whatever the umask says.
#[cfg(unix)]
const SOCKET_MODE: u32 = 0o600;

/// The runtime dir where the session has one, Look's own data dir otherwise:
/// `~/.local/share/look`, `%LOCALAPPDATA%\look`.
fn socket_path() -> std::io::Result<PathBuf> {
    if let Some(path) = std::env::var_os(SOCKET_ENV) {
        return Ok(PathBuf::from(path));
    }
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os(RUNTIME_DIR_ENV).filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir).join(SOCKET_NAME));
    }
    let dir = linows_backend::files::local_data_dir().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(SOCKET_NAME))
}

/// `printf toggle | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/lookapp.sock`.
/// A launcher already answering gets `summon` instead, and the caller exits.
pub fn bind(summon: &str) -> std::io::Result<UnixListener> {
    let path = socket_path()?;
    if let Ok(mut running) = UnixStream::connect(&path) {
        let _ = running.write_all(summon.as_bytes());
        return Err(std::io::ErrorKind::AddrInUse.into());
    }
    // What a launcher that did not exit cleanly left behind.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(SOCKET_MODE))?;
    }
    Ok(listener)
}
