//! Platform pieces gpui 0.2.2 does not provide: AppKit calls on macOS, the
//! freedesktop equivalents on Linux, and Win32 calls on Windows.

// `objc` 0.2 macros probe a `cargo-clippy` feature that modern rustc flags.
#![allow(unexpected_cfgs)]

use gpui::Window;

/// Starts dragging the window from our custom title bar.
///
/// Call it on the first mouse move after a mouse down in the title bar, like
/// Zed does. Newer gpui implements this in `Window::start_window_move` with
/// `-[NSWindow performWindowDragWithEvent:]`; in 0.2.2 that method is a no-op
/// on macOS, so we send the same message ourselves.
#[cfg(target_os = "macos")]
pub fn start_window_drag(window: &Window) {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // `Window` also has an inherent `window_handle()`; ask the raw-window-handle trait.
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let view = appkit.ns_view.as_ptr() as *mut Object;

    // SAFETY: `view` is gpui's live NSView for this window (we are inside one of
    // its event handlers, on the main thread). All messages are standard AppKit
    // API, and null results are checked before use.
    unsafe {
        let ns_window: *mut Object = msg_send![view, window];
        if ns_window.is_null() {
            return;
        }
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let event: *mut Object = msg_send![app, currentEvent];
        if event.is_null() {
            return;
        }
        let _: () = msg_send![ns_window, performWindowDragWithEvent: event];
    }
}

/// Linux: ask the compositor to move the window.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn start_window_drag(window: &Window) {
    window.start_window_move();
}

/// Windows: nothing to start. The title bar is a drag area for gpui's hit
/// test (`WindowControlArea::Drag`), so the system moves the window itself,
/// as it does for a native title bar.
#[cfg(target_os = "windows")]
pub fn start_window_drag(_window: &Window) {}

/// Tells macOS whether the app looks dark or light, so system-drawn parts
/// (traffic lights, menus, scroll bars, permission sheets) and other apps
/// asking for our appearance match the theme instead of the system setting.
#[cfg(target_os = "macos")]
pub fn set_app_appearance(dark: bool) {
    use std::ffi::CString;

    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};

    let name = if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    };
    let Ok(name) = CString::new(name) else {
        return;
    };
    // SAFETY: called on the main thread after AppKit finished launching; all
    // messages are standard AppKit API and null results are checked.
    unsafe {
        let name: *mut Object = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
        let appearance: *mut Object = msg_send![class!(NSAppearance), appearanceNamed: name];
        if appearance.is_null() {
            return;
        }
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setAppearance: appearance];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_app_appearance(_dark: bool) {}

/// Moves a file to the Trash, so a deleted session can still be restored.
#[cfg(target_os = "macos")]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    use objc::runtime::{NO, Object};
    use objc::{class, msg_send, sel, sel_impl};

    let path_c = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    // SAFETY: standard Foundation calls on the main thread; the out-pointers
    // are valid for the duration of the call and results are checked.
    unsafe {
        let string: *mut Object =
            msg_send![class!(NSString), stringWithUTF8String: path_c.as_ptr()];
        let url: *mut Object = msg_send![class!(NSURL), fileURLWithPath: string];
        let manager: *mut Object = msg_send![class!(NSFileManager), defaultManager];
        let mut error: *mut Object = std::ptr::null_mut();
        let ok: objc::runtime::BOOL = msg_send![
            manager,
            trashItemAtURL: url
            resultingItemURL: std::ptr::null_mut::<*mut Object>()
            error: &mut error
        ];
        if ok != NO {
            return Ok(());
        }
        if error.is_null() {
            return Err(t!("trash-failed"));
        }
        let description: *mut Object = msg_send![error, localizedDescription];
        let utf8: *const std::os::raw::c_char = msg_send![description, UTF8String];
        Err(std::ffi::CStr::from_ptr(utf8)
            .to_string_lossy()
            .into_owned())
    }
}

/// Windows: the Recycle Bin, through the .NET API that knows about it.
#[cfg(target_os = "windows")]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    // delete_file wants single quotes; PowerShell escapes them by doubling.
    let escaped = path.display().to_string().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{escaped}', \
         'OnlyErrorDialogs', 'SendToRecycleBin')"
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if message.is_empty() {
            t!("trash-failed-recycle-bin")
        } else {
            message
        })
    }
}

/// `gio trash` (GLib, on GNOME and most other desktops), then `kioclient`
/// (KDE), then `trash-put` (trash-cli). Never deletes for good: without any of
/// them the file stays where it is.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use std::process::Command;

    let attempts: [(&str, &[&str]); 3] = [
        ("gio", &["trash", "--"]),
        ("kioclient", &["move"]),
        ("trash-put", &["--"]),
    ];
    for (program, args) in attempts {
        let mut command = Command::new(program);
        command.args(args).arg(path);
        if program == "kioclient" {
            command.arg("trash:/");
        }
        match command.output() {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => {
                let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(if message.is_empty() {
                    t!("trash-failed")
                } else {
                    message
                });
            }
            Err(_) => continue,
        }
    }
    Err(t!("trash-no-tool"))
}

/// Shows the file in Finder, Explorer or the Linux file manager.
pub fn reveal_in_file_manager(path: &std::path::Path) {
    use std::process::Command;

    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn().map(drop)
    } else if cfg!(target_os = "windows") {
        // `/select,<path>` opens the folder with the file selected; Explorer
        // treats a folder as "open it".
        Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map(drop)
    } else {
        // The freedesktop FileManager1 interface selects the file (Nautilus,
        // Dolphin, Nemo, Thunar…); otherwise just open its folder.
        let uri = file_uri(path);
        let selected = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("['{}']", uri.replace('\'', "%27")))
            .arg("")
            .output()
            .is_ok_and(|output| output.status.success());
        if selected {
            Ok(())
        } else {
            let folder = path.parent().unwrap_or(path);
            Command::new("xdg-open").arg(folder).spawn().map(drop)
        }
    };
    if let Err(error) = result {
        eprintln!("pi-gpui: could not reveal {}: {error}", path.display());
    }
}

/// Opens a file in Zed when it is installed, otherwise in the default editor.
pub fn open_in_editor(path: &std::path::Path) {
    use std::process::Command;

    let result = if cfg!(target_os = "macos") {
        let zed = std::path::Path::new("/Applications/Zed.app");
        let mut command = Command::new("open");
        if zed.exists() {
            command.arg("-a").arg(zed);
        } else {
            command.arg("-t");
        }
        command.arg(path).spawn().map(drop)
    } else if cfg!(target_os = "windows") {
        match crate::platform::find_executable("zed") {
            Some(zed) => Command::new(zed).arg(path).spawn().map(drop),
            // `start` (a cmd built-in) opens the file with its associated app.
            None => {
                let mut command = Command::new("cmd");
                command.args(["/C", "start", ""]).arg(path);
                hide_console(&mut command);
                command.spawn().map(drop)
            }
        }
    } else {
        // Zed's CLI is `zed`, or `zeditor` in some distributions' packages.
        match ["zed", "zeditor"]
            .into_iter()
            .find(|program| crate::platform::find_executable(program).is_some())
        {
            Some(zed) => Command::new(zed).arg(path).spawn().map(drop),
            None => Command::new("xdg-open").arg(path).spawn().map(drop),
        }
    };
    if let Err(error) = result {
        eprintln!("pi-gpui: could not open {}: {error}", path.display());
    }
}

/// `file://` URI with the bytes that need it percent-encoded.
#[cfg(not(target_os = "windows"))]
fn file_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;

    let mut uri = String::from("file://");
    push_percent_encoded(&mut uri, path.as_os_str().as_bytes(), b"/-._~");
    uri
}

/// `C:\Users\me\my app` → `file:///C:/Users/me/my%20app`.
#[cfg(target_os = "windows")]
fn file_uri(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    // `canonicalize` returns `\\?\C:\…`; the prefix is not part of the path.
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let text = text.replace('\\', "/");
    if let Some(unc) = text.strip_prefix("//") {
        // `\\server\share\file` → `file://server/share/file`.
        let mut uri = String::from("file://");
        push_percent_encoded(&mut uri, unc.as_bytes(), b"/-._~");
        uri
    } else {
        let mut uri = String::from("file:///");
        push_percent_encoded(&mut uri, text.trim_start_matches('/').as_bytes(), b"/-._~:");
        uri
    }
}

fn push_percent_encoded(uri: &mut String, bytes: &[u8], safe: &[u8]) {
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || safe.contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
}

/// Files copied in Finder (file URLs on the general pasteboard).
#[cfg(target_os = "macos")]
pub fn clipboard_file_paths() -> Vec<std::path::PathBuf> {
    use std::ffi::{CStr, CString};

    use objc::runtime::{Class, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};

    let Ok(key) = CString::new("NSPasteboardURLReadingFileURLsOnlyKey") else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    // SAFETY: standard AppKit/Foundation calls on the main thread; every
    // returned object is checked for null before use.
    unsafe {
        let pasteboard: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
        if pasteboard.is_null() {
            return paths;
        }
        let url_class: *const Class = class!(NSURL);
        let classes: *mut Object = msg_send![class!(NSArray), arrayWithObject: url_class];
        let key: *mut Object = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
        let yes: *mut Object = msg_send![class!(NSNumber), numberWithBool: YES];
        let options: *mut Object =
            msg_send![class!(NSDictionary), dictionaryWithObject: yes forKey: key];
        let urls: *mut Object =
            msg_send![pasteboard, readObjectsForClasses: classes options: options];
        if urls.is_null() {
            return paths;
        }
        let count: usize = msg_send![urls, count];
        for index in 0..count {
            let url: *mut Object = msg_send![urls, objectAtIndex: index];
            let path: *mut Object = msg_send![url, path];
            if path.is_null() {
                continue;
            }
            let utf8: *const std::os::raw::c_char = msg_send![path, UTF8String];
            if !utf8.is_null() {
                paths.push(std::path::PathBuf::from(
                    CStr::from_ptr(utf8).to_string_lossy().into_owned(),
                ));
            }
        }
    }
    paths
}

/// Files copied in Explorer (a `CF_HDROP` on the clipboard).
#[cfg(target_os = "windows")]
pub fn clipboard_file_paths() -> Vec<std::path::PathBuf> {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    // `DragQueryFileW` asks for the count with this index.
    const FILES_COUNT: u32 = 0xFFFF_FFFF;
    let mut paths = Vec::new();
    // SAFETY: standard clipboard API. The clipboard is closed on every path,
    // and the returned handles are only read while it stays open.
    unsafe {
        if OpenClipboard(None).is_err() {
            return paths;
        }
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok()
            && let Ok(data) = GetClipboardData(CF_HDROP.0 as u32)
        {
            let hdrop = HDROP(data.0);
            for index in 0..DragQueryFileW(hdrop, FILES_COUNT, None) {
                let length = DragQueryFileW(hdrop, index, None) as usize;
                let mut buffer = vec![0u16; length + 1];
                if DragQueryFileW(hdrop, index, Some(&mut buffer)) == 0 {
                    continue;
                }
                buffer.truncate(length);
                paths.push(std::path::PathBuf::from(String::from_utf16_lossy(&buffer)));
            }
        }
        let _ = CloseClipboard();
    }
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn clipboard_file_paths() -> Vec<std::path::PathBuf> {
    Vec::new()
}

/// A timestamp as the local clock shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1–12.
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[cfg(unix)]
pub fn local_time(ms: i64) -> LocalTime {
    let seconds = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r only writes into the struct we pass.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut tm);
        tm
    };
    LocalTime {
        year: 1900 + tm.tm_year,
        month: (tm.tm_mon + 1).clamp(1, 12) as u32,
        day: tm.tm_mday.clamp(1, 31) as u32,
        hour: tm.tm_hour.clamp(0, 23) as u32,
        minute: tm.tm_min.clamp(0, 59) as u32,
        second: tm.tm_sec.clamp(0, 60) as u32,
    }
}

#[cfg(target_os = "windows")]
pub fn local_time(ms: i64) -> LocalTime {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    // FILETIME counts 100 ns ticks since 1601; Unix time counts seconds since 1970.
    const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let ticks = (ms.max(0) as i128 * 10_000 + UNIX_EPOCH_TICKS).min(u64::MAX as i128) as u64;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: both calls only write into SYSTEMTIME values we own; passing no
    // time zone means the current one, with its daylight saving rule.
    let converted = unsafe {
        FileTimeToSystemTime(&file_time, &mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
    };
    if !converted {
        return LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        };
    }
    LocalTime {
        year: local.wYear as i32,
        month: local.wMonth as u32,
        day: local.wDay as u32,
        hour: local.wHour as u32,
        minute: local.wMinute as u32,
        second: local.wSecond as u32,
    }
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Keeps a console window from appearing when a GUI app starts a console
/// program. On other systems there is nothing to hide.
pub fn hide_console(command: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = command;
    }
}

/// Stops a child and, on Windows, the processes it started. `cmd /c pi.cmd`
/// leaves node as a grandchild, which a plain `kill` would keep running.
pub fn kill_process_tree(child: &mut std::process::Child) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::process::Command;

        let mut command = Command::new("taskkill");
        command.args(["/PID", &child.id().to_string(), "/T", "/F"]);
        hide_console(&mut command);
        if command.status().is_ok_and(|status| status.success()) {
            return Ok(());
        }
    }
    child.kill()
}

/// Asks for one or more folders with the system open panel.
///
/// gpui builds a new `NSOpenPanel` for every prompt, and building one blocks
/// the main thread while AppKit connects to its out-of-process panel service
/// (about half a second the first time, 150 ms after that). We build the panel
/// once and reuse it, so only the first prompt pays that cost.
///
/// Must not be polled while gpui is mid-update: call it from a spawned task.
#[cfg(target_os = "macos")]
pub async fn pick_folders(
    prompt: impl Into<String> + 'static,
) -> Result<Option<Vec<std::path::PathBuf>>, String> {
    pick(prompt.into(), Choice::Folders).await
}

/// The same panel, choosing one file instead: a release archive to install.
#[cfg(target_os = "macos")]
pub async fn pick_file(
    prompt: impl Into<String> + 'static,
) -> Result<Option<Vec<std::path::PathBuf>>, String> {
    pick(prompt.into(), Choice::OneFile).await
}

/// What the panel accepts.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Folders,
    #[cfg(target_os = "macos")]
    OneFile,
}

#[cfg(target_os = "macos")]
async fn pick(prompt: String, choice: Choice) -> Result<Option<Vec<std::path::PathBuf>>, String> {
    use std::cell::{Cell, RefCell};
    use std::ffi::{CStr, CString};

    use block::ConcreteBlock;
    use futures::channel::oneshot;
    use objc::runtime::{NO, Object, YES};
    use objc::{class, msg_send, sel, sel_impl};

    thread_local! {
        static PANEL: Cell<*mut Object> = const { Cell::new(std::ptr::null_mut()) };
    }
    const MODAL_RESPONSE_OK: isize = 1;

    let prompt = CString::new(prompt).map_err(|error| error.to_string())?;
    let (done_tx, done_rx) = oneshot::channel::<Option<Vec<std::path::PathBuf>>>();
    // SAFETY: runs on the main thread (gpui's foreground executor). The panel
    // is retained for the life of the app, so the pointer the completion block
    // captures stays valid; all other messages are standard AppKit API.
    unsafe {
        let mut panel = PANEL.with(Cell::get);
        if panel.is_null() {
            panel = msg_send![class!(NSOpenPanel), openPanel];
            if panel.is_null() {
                return Err("NSOpenPanel is unavailable".to_string());
            }
            let _: *mut Object = msg_send![panel, retain];
            PANEL.with(|cell| cell.set(panel));
        }
        let visible: objc::runtime::BOOL = msg_send![panel, isVisible];
        if visible != NO {
            // Already asking; bring it forward instead of starting a second prompt.
            let _: () = msg_send![panel, makeKeyAndOrderFront: std::ptr::null_mut::<Object>()];
            return Ok(None);
        }
        let folders = matches!(choice, Choice::Folders);
        let _: () = msg_send![panel, setCanChooseDirectories: if folders { YES } else { NO }];
        let _: () = msg_send![panel, setCanChooseFiles: if folders { NO } else { YES }];
        let _: () = msg_send![panel, setAllowsMultipleSelection: if folders { YES } else { NO }];
        let _: () = msg_send![panel, setCanCreateDirectories: if folders { YES } else { NO }];
        let _: () = msg_send![panel, setResolvesAliases: NO];
        let prompt: *mut Object =
            msg_send![class!(NSString), stringWithUTF8String: prompt.as_ptr()];
        let _: () = msg_send![panel, setPrompt: prompt];

        let done_tx = RefCell::new(Some(done_tx));
        let block = ConcreteBlock::new(move |response: isize| {
            let mut paths = Vec::new();
            if response == MODAL_RESPONSE_OK {
                let urls: *mut Object = msg_send![panel, URLs];
                let count: usize = if urls.is_null() {
                    0
                } else {
                    msg_send![urls, count]
                };
                for index in 0..count {
                    let url: *mut Object = msg_send![urls, objectAtIndex: index];
                    let path: *mut Object = msg_send![url, path];
                    if path.is_null() {
                        continue;
                    }
                    let utf8: *const std::os::raw::c_char = msg_send![path, UTF8String];
                    if !utf8.is_null() {
                        paths.push(std::path::PathBuf::from(
                            CStr::from_ptr(utf8).to_string_lossy().into_owned(),
                        ));
                    }
                }
            }
            if let Some(done_tx) = done_tx.borrow_mut().take() {
                let _ = done_tx.send((response == MODAL_RESPONSE_OK).then_some(paths));
            }
        });
        let block = block.copy();
        let _: () = msg_send![panel, beginWithCompletionHandler: &*block];
    }
    Ok(done_rx.await.unwrap_or(None))
}

// Locating executables the way a login shell would, and the `PATH` a child
// of this app should see. Was `src/pi.rs`'s lookup for pi and its `node`;
// the plugin host uses the same two things.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long a login shell may take to answer `command -v`.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

pub fn find_executable(name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH")
        && let Some(found) = std::env::split_paths(&path)
            .map(|directory| directory.join(name))
            .find(|candidate| candidate.is_file())
    {
        return Some(found);
    }

    // `name` comes from our code or a plugin manifest: only plain names are looked up.
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    {
        return None;
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| {
        OsString::from(if cfg!(target_os = "macos") {
            "/bin/zsh"
        } else {
            "/bin/bash"
        })
    });
    let output = run_with_timeout(
        Command::new(shell).args(["-ilc", &format!("command -v {name}")]),
        COMMAND_TIMEOUT,
    )
    .ok()?;

    // Interactive shells may print banners; the answer is the last absolute path.
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with('/'))
        .map(PathBuf::from)
        .filter(|path| path.is_file())
}

/// pi is usually a `#!/usr/bin/env node` script, so the child needs `node` on
/// PATH: the executable's directory comes first (nvm puts `node` there), and
/// a node found elsewhere by the last check goes last. Does not block.
pub fn path_with_executable_dir(executable: &Path) -> OsString {
    child_path(executable, std::env::var_os("PATH").as_deref(), None)
}

/// `node_directory` goes after the inherited PATH: it only fills the gap when
/// nothing else provides `node` and never changes which tools win.
pub fn child_path(
    executable: &Path,
    inherited: Option<&OsStr>,
    node_directory: Option<&Path>,
) -> OsString {
    let mut directories: Vec<PathBuf> = executable
        .parent()
        .map(|directory| vec![directory.to_path_buf()])
        .unwrap_or_default();
    if let Some(path) = inherited {
        directories.extend(std::env::split_paths(path));
    }
    if let Some(node_directory) = node_directory
        && !directories
            .iter()
            .any(|directory| directory == node_directory)
    {
        directories.push(node_directory.to_path_buf());
    }
    std::env::join_paths(directories).unwrap_or_default()
}

pub fn run_with_timeout(command: &mut Command, timeout: Duration) -> Result<String, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;

    let mut stdout = child.stdout.take().ok_or("stdout is unavailable")?;
    let mut stderr = child.stderr.take().ok_or("stderr is unavailable")?;
    let reader = thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).map(|_| text)
    });
    // Read stderr too, so a chatty child cannot block on a full pipe; its
    // last line explains failures (e.g. "env: node: No such file or directory").
    let error_reader = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader
                    .join()
                    .map_err(|_| "the reader thread panicked".to_string())?
                    .map_err(|error| error.to_string())?;
                let error_text = error_reader.join().unwrap_or_default();
                return if status.success() {
                    Ok(text)
                } else {
                    match error_text
                        .lines()
                        .rev()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                    {
                        Some(line) => Err(line.to_string()),
                        None => Err(format!("exited with {status}")),
                    }
                };
            }
            Ok(None) if started.elapsed() > timeout => {
                if let Err(error) = child.kill() {
                    return Err(format!("timed out and could not be stopped: {error}"));
                }
                return Err(format!("no answer within {} s", timeout.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// Fills environment variables the app needs from the login shell.
///
/// An app started from Finder, the Dock or `open` inherits launchd's
/// environment, not the one in `.zshrc`: `export MAGPIE_API_KEY=…` is invisible
/// to it, and every `bearer_env` provider looks unconfigured. Reading the
/// login shell once at startup is what other Mac apps do (and what
/// `find_executable` already does for `PATH`).
///
/// Only names that are missing are read, and the shell is asked to print just
/// those: a variable that is already set keeps its value, and nothing here
/// logs a secret.
pub fn import_from_login_shell(names: &[String]) {
    let missing: Vec<&String> = names
        .iter()
        .filter(|name| !name.is_empty() && std::env::var_os(name.as_str()).is_none())
        .collect();
    if missing.is_empty() {
        return;
    }
    // Only plain names: they are spliced into a shell command.
    let missing: Vec<&&String> = missing
        .iter()
        .filter(|name| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect();
    if missing.is_empty() {
        return;
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| {
        OsString::from(if cfg!(target_os = "macos") {
            "/bin/zsh"
        } else {
            "/bin/bash"
        })
    });
    // Each name is printed as `name=value` on its own line. `printf '%s\n'`
    // keeps the value byte-exact even with spaces or newlines in it.
    let script = missing
        .iter()
        .map(|name| format!("printf '%s\\n' \"${{{name}}}\""))
        .collect::<Vec<_>>()
        .join("; ");
    let Ok(output) = run_with_timeout(
        Command::new(shell).args(["-ilc", &script]),
        COMMAND_TIMEOUT,
    ) else {
        return;
    };
    for (name, value) in missing.iter().zip(output.lines()) {
        // An unset variable prints an empty line; that is not a value.
        if !value.is_empty() {
            // SAFETY: called once at startup, before any thread reads the
            // environment, and each name is set at most once.
            unsafe { std::env::set_var(name.as_str(), value) };
        }
    }
}

/// `path` with its symlinks resolved, written the way the rest of the system
/// writes it. On Windows `canonicalize` answers in the verbatim form,
/// `\\?\C:\Users\me`: pi names its session folders after the plain path,
/// and `cmd.exe` cannot work in a verbatim one.
pub fn canonical(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    path.canonicalize()
        .map(|path| without_verbatim_prefix(&path))
}

/// The path without Windows' verbatim prefix; any other path, and every path
/// on other systems, comes back as it is. Also for paths saved by versions
/// that kept the prefix.
pub fn without_verbatim_prefix(path: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(plain) = path.to_str().and_then(strip_verbatim) {
        return std::path::PathBuf::from(plain);
    }
    path.to_path_buf()
}

/// `\\?\C:\Users\me` → `C:\Users\me`, `\\?\UNC\server\share` → `\\server\share`.
#[cfg(any(target_os = "windows", test))]
fn strip_verbatim(text: &str) -> Option<String> {
    let rest = text.strip_prefix(r"\\?\")?;
    Some(match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => rest.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn only_plain_names_are_imported() {
        // The names are spliced into a shell command, so anything that is not
        // `[A-Za-z0-9_]` must never reach it - a name like `A; rm -rf /`
        // would otherwise run.
        let is_plain = |name: &str| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        assert!(is_plain("MAGPIE_API_KEY"));
        assert!(is_plain("_x1"));
        assert!(!is_plain(""));
        assert!(!is_plain("A; rm -rf /"));
        assert!(!is_plain("A$B"));
        assert!(!is_plain("A B"));
    }

    #[test]
    fn a_plain_name_is_lookable_and_a_path_is_not() {
        // The shell lookup only runs for plain names, so an injected path
        // would never be executed.
        assert!("git".chars().all(is_name_character));
        assert!(!"/bin/sh".chars().all(is_name_character));
        assert!(!"a;rm".chars().all(is_name_character));
    }

    fn is_name_character(c: char) -> bool {
        c.is_ascii_alphanumeric() || "-_.".contains(c)
    }

    #[test]
    fn node_directory_goes_after_the_inherited_path() {
        let path = child_path(
            Path::new("/pi/bin/pi"),
            Some(OsStr::new("/usr/bin:/bin")),
            Some(Path::new("/mise/node/bin")),
        );
        assert_eq!(path, OsString::from("/pi/bin:/usr/bin:/bin:/mise/node/bin"));
    }

    #[test]
    fn node_directory_already_on_the_path_keeps_its_place() {
        let path = child_path(
            Path::new("/pi/bin/pi"),
            Some(OsStr::new("/pyenv/shims:/usr/bin")),
            Some(Path::new("/usr/bin")),
        );
        assert_eq!(path, OsString::from("/pi/bin:/pyenv/shims:/usr/bin"));
    }

    #[test]
    fn path_without_a_remembered_node_is_unchanged() {
        let path = child_path(Path::new("/pi/bin/pi"), Some(OsStr::new("/usr/bin")), None);
        assert_eq!(path, OsString::from("/pi/bin:/usr/bin"));
    }

    #[test]
    fn the_verbatim_prefix_comes_off_a_windows_path() {
        assert_eq!(
            strip_verbatim(r"\\?\C:\Users\JC").as_deref(),
            Some(r"C:\Users\JC")
        );
        assert_eq!(
            strip_verbatim(r"\\?\UNC\server\share\project").as_deref(),
            Some(r"\\server\share\project")
        );
        assert_eq!(strip_verbatim(r"C:\Users\JC"), None);
        assert_eq!(strip_verbatim(r"\\server\share"), None);
        assert_eq!(strip_verbatim("/Users/me"), None);
    }

    /// The folder pi keeps a project's sessions in is named after this path.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_canonical_path_is_a_plain_one() {
        let path = canonical(&std::env::temp_dir()).unwrap();
        assert!(!path.to_string_lossy().starts_with(r"\\?\"), "{path:?}");
        assert!(path.is_dir());
    }
}
