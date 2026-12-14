//! One app per user. macOS routes `pi-gpui://` links and reopening to the
//! running app by itself; on Linux and Windows every launch (from the dock, a
//! link handler or a terminal) is a new process. The first one listens on a
//! socket (`$XDG_RUNTIME_DIR` on Linux, a named pipe on Windows); later ones
//! hand it their link and exit.

/// Sent when the app is launched again without a link: bring it forward.
pub const ACTIVATE: &str = "activate";

/// Hands `message` to an app that is already running. `true` when it took
/// it, so this process should exit.
pub fn forward(message: &str) -> bool {
    #[cfg(unix)]
    {
        unix::forward(message)
    }
    #[cfg(target_os = "windows")]
    {
        windows_impl::forward(message)
    }
}

/// Listens for later launches; each message goes to `deliver` on a
/// background thread.
pub fn listen(deliver: impl Fn(String) + Send + 'static) {
    #[cfg(unix)]
    unix::listen(deliver);
    #[cfg(target_os = "windows")]
    windows_impl::listen(deliver);
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;

    /// Hands `message` to an app that is already running. `true` when it took
    /// it, so this process should exit.
    pub fn forward(message: &str) -> bool {
        let Some(path) = socket_path() else {
            return false;
        };
        let Ok(mut stream) = UnixStream::connect(&path) else {
            return false;
        };
        stream.write_all(format!("{message}\n").as_bytes()).is_ok()
    }

    pub fn listen(deliver: impl Fn(String) + Send + 'static) {
        let Some(path) = socket_path() else {
            return;
        };
        // `forward` found nobody listening, so a file left here is stale.
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("pi-gpui: cannot listen on {}: {error}", path.display());
                return;
            }
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                if BufReader::new(stream).read_line(&mut line).is_ok() {
                    let message = line.trim().to_string();
                    if !message.is_empty() {
                        deliver(message);
                    }
                }
            }
        });
    }

    fn socket_path() -> Option<PathBuf> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_dir())?;
        // Development builds keep to themselves, so `cargo run` works while the
        // installed app is open.
        Some(runtime.join(if cfg!(debug_assertions) {
            "pi-gpui-dev.sock"
        } else {
            "pi-gpui.sock"
        }))
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::fs::File;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::windows::io::{FromRawHandle as _, RawHandle};

    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, NAMED_PIPE_MODE, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::core::PCWSTR;

    /// Hands `message` to an app that is already running. `true` when it took
    /// it, so this process should exit.
    pub fn forward(message: &str) -> bool {
        let Some(mut path) = pipe_path() else {
            return false;
        };
        path.push(0);
        // SAFETY: the path is null-terminated and outlives the call; the pipe
        // handle becomes a File, which closes it.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        let Ok(handle) = opened else {
            return false;
        };
        // SAFETY: CreateFileW returned this handle and nothing else owns it.
        let mut pipe = unsafe { File::from_raw_handle(handle.0 as RawHandle) };
        pipe.write_all(format!("{message}\n").as_bytes()).is_ok()
    }

    pub fn listen(deliver: impl Fn(String) + Send + 'static) {
        let Some(mut path) = pipe_path() else {
            return;
        };
        path.push(0);
        std::thread::spawn(move || {
            loop {
                // A new instance for every connection: pipes serve one client.
                // SAFETY: the path is null-terminated and outlives the call.
                let handle = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(path.as_ptr()),
                        PIPE_ACCESS_DUPLEX,
                        NAMED_PIPE_MODE(PIPE_TYPE_BYTE.0 | PIPE_READMODE_BYTE.0 | PIPE_WAIT.0),
                        PIPE_UNLIMITED_INSTANCES,
                        4096,
                        4096,
                        0,
                        None,
                    )
                };
                if handle.is_invalid() {
                    let error = std::io::Error::last_os_error();
                    eprintln!("pi-gpui: cannot listen on a named pipe: {error}");
                    return;
                }
                // SAFETY: a client may have connected between creating the pipe
                // and this call; that error is expected and harmless.
                unsafe {
                    let _ = ConnectNamedPipe(handle, None);
                }
                // SAFETY: the pipe handle is open and nothing else owns it.
                let pipe = unsafe { File::from_raw_handle(handle.0 as RawHandle) };
                let mut line = String::new();
                if BufReader::new(pipe).read_line(&mut line).is_ok() {
                    let message = line.trim().to_string();
                    if !message.is_empty() {
                        deliver(message);
                    }
                }
            }
        });
    }

    /// `\\.\pipe\pi-gpui-<user>[-dev]`, the Windows socket in the user's
    /// session. The default security descriptor keeps other users out.
    fn pipe_path() -> Option<Vec<u16>> {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_string());
        let user: String = user
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character
                } else {
                    '_'
                }
            })
            .collect();
        let name = if cfg!(debug_assertions) {
            format!("pi-gpui-{user}-dev")
        } else {
            format!("pi-gpui-{user}")
        };
        Some(format!(r"\\.\pipe\{name}").encode_utf16().collect())
    }
}
