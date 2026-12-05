//! What differs between macOS, Linux and Windows: how other programs are
//! started, where the owner's own folders are, how a folder is shown, and how
//! paths are given to MAME.

use std::{
    ffi::OsStr,
    io,
    path::{Component, Path, PathBuf},
    process::Command,
};

/// A program to run. On Windows it gets no console window: Insert Pizza is a
/// windowed program there, and each command-line tool it starts (MAME, curl,
/// tar...) would otherwise flash a black window over the selector.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// `path` made absolute with every link resolved, written the usual way:
/// on Windows C:\..., not \\?\C:\..., which MAME does not read and where a
/// path joined with "logs/x" is not found.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

#[cfg(windows)]
fn plain(path: PathBuf) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Prefix;
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let usual = match path.components().next() {
        // \\?\C:\x -> C:\x
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_)) => wide[4..].to_vec(),
        // \\?\UNC\server\share\x -> \\server\share\x
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimUNC(..)) => {
            [&[u16::from(b'\\'); 2][..], &wide[8..]].concat()
        }
        _ => return path,
    };
    PathBuf::from(std::ffi::OsString::from_wide(&usual))
}

#[cfg(not(windows))]
fn plain(path: PathBuf) -> PathBuf {
    path
}

/// `path` seen from the folder `base`, both absolute: "logs/x" inside it,
/// "../y" beside it. None when there is no way from one to the other, as
/// between two drives on Windows.
pub fn relative(base: &Path, path: &Path) -> Option<PathBuf> {
    if !base.is_absolute() || !path.is_absolute() {
        return None;
    }
    let same = |a: &Component<'_>, b: &Component<'_>| {
        if cfg!(windows) { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) } else { a == b }
    };
    let base: Vec<Component<'_>> = base.components().collect();
    let path: Vec<Component<'_>> = path.components().collect();
    let shared = base.iter().zip(&path).take_while(|(a, b)| same(a, b)).count();
    let root = base.iter().take_while(|part| !matches!(part, Component::Normal(_))).count();
    if shared < root || base[shared..].iter().any(|part| !matches!(part, Component::Normal(_))) {
        return None;
    }
    let mut relative: PathBuf = base[shared..].iter().map(|_| Component::ParentDir).collect();
    relative.extend(&path[shared..]);
    if relative.as_os_str().is_empty() {
        relative.push(Component::CurDir);
    }
    Some(relative)
}

/// How to name `path` to MAME running in `folder`. On Windows, MAME's Lua
/// opens files with the C library, which reads a name in the system's old
/// code page: a path through C:\Users\Hélène\ is not found. Seen from the
/// folder MAME runs in, the part both paths share is left out, and the
/// owner's own folder with it. Elsewhere the path is given as it is.
pub fn for_mame(folder: &Path, path: &Path) -> PathBuf {
    if cfg!(windows) {
        relative(folder, path).unwrap_or_else(|| path.to_owned())
    } else {
        path.to_owned()
    }
}

/// The owner's home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

pub enum Folder {
    Desktop,
    Documents,
}

/// The owner's desktop or documents folder, when it exists.
pub fn folder(which: Folder) -> Option<PathBuf> {
    let name = match which {
        Folder::Desktop => "Desktop",
        Folder::Documents => "Documents",
    };
    #[cfg(windows)]
    let found = known_folder(match which {
        Folder::Desktop => &windows_sys::Win32::UI::Shell::FOLDERID_Desktop,
        Folder::Documents => &windows_sys::Win32::UI::Shell::FOLDERID_Documents,
    });
    // Linux desktops name these folders in the owner's language.
    #[cfg(target_os = "linux")]
    let found = command("xdg-user-dir")
        .arg(name.to_uppercase())
        .output()
        .ok()
        .map(|output| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
        .filter(|path| path.is_dir() && Some(path) != home().as_ref());
    #[cfg(not(any(windows, target_os = "linux")))]
    let found: Option<PathBuf> = None;
    found.or_else(|| home().map(|home| home.join(name))).filter(|path| path.is_dir())
}

/// A folder of the owner's that Windows knows by its id (it can be moved, to
/// OneDrive for one).
#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: Windows writes a string it allocated into `raw`, freed below
    // whether the call worked or not, as its documentation asks.
    unsafe {
        let found = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut raw) == 0;
        let path = (found && !raw.is_null()).then(|| {
            let length = (0..).take_while(|&at| *raw.add(at) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, length)))
        });
        CoTaskMemFree(raw.cast());
        path
    }
}

/// The command that shows `path` in the system's file manager: the folder
/// opened, or with `select`, the file picked out in its folder.
pub fn file_manager(path: &Path, select: bool) -> Command {
    if cfg!(target_os = "macos") {
        let mut open = command("open");
        if select {
            open.arg("-R");
        }
        open.arg(path);
        open
    } else if cfg!(windows) {
        let mut explorer = command("explorer");
        #[cfg(windows)]
        if select {
            use std::os::windows::process::CommandExt;
            // Explorer reads /select,"path" itself: quoted whole, the
            // argument would open the Documents folder instead.
            let mut argument = std::ffi::OsString::from("/select,\"");
            argument.push(path);
            argument.push("\"");
            explorer.raw_arg(argument);
            return explorer;
        }
        explorer.arg(path);
        explorer
    } else {
        let mut open = command("xdg-open");
        open.arg(if select { path.parent().unwrap_or(path) } else { path });
        open
    }
}

/// On Windows, where Insert Pizza runs without a console of its own: write
/// to the console of the terminal it was started from, if any, so that
/// --help and errors show there. Pipes (an assistant talking to
/// `insert-pizza mcp`) are kept as they are.
pub fn attach_console() {
    #[cfg(windows)]
    // SAFETY: plain calls to the console functions; the handle opened is
    // kept for the life of the program, as standard handles are.
    unsafe {
        use windows_sys::Win32::{
            Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
            System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle},
        };
        let missing = |id| {
            let handle = GetStdHandle(id);
            handle.is_null() || handle == INVALID_HANDLE_VALUE
        };
        let streams = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
        if !streams.into_iter().any(missing) || AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        let console = CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if console != INVALID_HANDLE_VALUE {
            for id in streams.into_iter().filter(|id| missing(*id)) {
                SetStdHandle(id, console);
            }
        }
    }
}

/// The display `window` is on, as Windows names it ("\\.\DISPLAY2"), which
/// is how MAME's -screen option names it there.
#[cfg(windows)]
pub fn window_display(window: &sdl3::video::Window) -> Option<String> {
    use sdl3::sys::{
        properties::SDL_GetPointerProperty,
        video::{SDL_GetWindowProperties, SDL_PROP_WINDOW_WIN32_HWND_POINTER},
    };
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};
    // SAFETY: the window handle comes from SDL's live window; the monitor
    // information is written into a struct of the size announced.
    unsafe {
        let handle = SDL_GetPointerProperty(SDL_GetWindowProperties(window.raw()), SDL_PROP_WINDOW_WIN32_HWND_POINTER, std::ptr::null_mut());
        if handle.is_null() {
            return None;
        }
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) == 0 {
            return None;
        }
        let length = info.szDevice.iter().position(|&unit| unit == 0).unwrap_or(info.szDevice.len());
        Some(String::from_utf16_lossy(&info.szDevice[..length])).filter(|name| !name.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_seen_from_a_folder() {
        let root = if cfg!(windows) { PathBuf::from(r"C:\") } else { PathBuf::from("/") };
        let data = root.join("Users").join("Hélène").join("Insert Pizza");
        let inside = data.join("logs").join("mods.txt");
        assert_eq!(relative(&data, &inside), Some(Path::new("logs").join("mods.txt")));
        let beside = root.join("Users").join("Hélène").join("Temp").join("lab");
        assert_eq!(relative(&data, &beside), Some(Path::new("..").join("Temp").join("lab")));
        assert_eq!(relative(&data, &data), Some(PathBuf::from(".")));
        assert_eq!(relative(&data, &root.join("mame")), Some(["..", "..", "..", "mame"].iter().collect()));
        assert_eq!(relative(&data, Path::new("logs")), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_are_plain_and_drives_apart() {
        assert_eq!(plain(PathBuf::from(r"\\?\C:\Users\x")), PathBuf::from(r"C:\Users\x"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\server\share\x")), PathBuf::from(r"\\server\share\x"));
        assert_eq!(relative(Path::new(r"C:\data"), Path::new(r"D:\games")), None);
        assert_eq!(relative(Path::new(r"C:\Data"), Path::new(r"c:\data\roms")), Some(PathBuf::from("roms")));
    }
}
