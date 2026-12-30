//! What the app asks Windows: drives, administrator rights and Explorer.

use crate::Drive;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType, TokenElevationTypeLimited};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

fn wide_text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|&c| c == 0).next().unwrap_or_default())
}

/// Size of a drive and what is free on it.
pub fn space(root: &str) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0, 0);
    // SAFETY: both targets are valid for the whole call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((total, free))
}

pub fn drives() -> Vec<Drive> {
    // SAFETY: simple queries; the label buffer outlives its call.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let name = HSTRING::from(&root);
            // 2 = removable, 3 = fixed
            if !matches!(unsafe { GetDriveTypeW(&name) }, 2 | 3) {
                return None;
            }
            let (total, free) = space(&root)?;
            let mut label = [0u16; 261];
            let _ = unsafe { GetVolumeInformationW(&name, Some(&mut label), None, None, None, None) };
            Some(Drive { root, label: wide_text(&label), total, free })
        })
        .collect()
}

/// A whole drive, not a folder on it.
pub fn is_drive(root: &str) -> bool {
    root.len() <= 3
}

/// Tells two USB sticks apart that both get the letter E.
pub fn serial(root: &str) -> u32 {
    let Some(drive) = root.get(..2).filter(|d| d.ends_with(':')) else { return 0 };
    let mut serial = 0;
    // SAFETY: the target is valid for the whole call.
    let _ = unsafe { GetVolumeInformationW(&HSTRING::from(format!("{drive}\\")), None, Some(&mut serial), None, None, None) };
    serial
}

/// Where apps keep their own files.
pub fn data_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

pub fn is_admin() -> bool {
    // SAFETY: no arguments, only reads the current process token.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Opens a second copy with administrator rights. False when the user said no.
pub fn ask_for_access() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    // SAFETY: all strings are zero-terminated and outlive the call.
    let opened = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // Values up to 32 mean it failed or the user said no
    opened.0 as usize > 32
}

/// Whether this account can become administrator by just clicking Yes. For others
/// Windows asks for someone else's password, and the app would run as that person.
fn can_become_admin() -> bool {
    let (mut token, mut kind, mut got) = (HANDLE::default(), TOKEN_ELEVATION_TYPE::default(), 0);
    // SAFETY: the sizes match the variables written to, and the token is closed.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let read = GetTokenInformation(token, TokenElevationType, Some((&raw mut kind).cast()), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut got);
        let _ = CloseHandle(token);
        read.is_ok() && kind == TokenElevationTypeLimited
    }
}

/// Runs before the window opens. False when another copy takes over.
pub fn before_window() -> bool {
    // The fast scan needs administrator rights, so that is asked before anything
    // opens. With a no it goes on without. `--no-admin` skips the question.
    let ask = !cfg!(debug_assertions) && !std::env::args().any(|a| a == "--no-admin");
    if ask && !is_admin() && can_become_admin() && ask_for_access() {
        return false;
    }

    // The admin copy starts while the normal one is still closing, and WebView2
    // can't share its files between the two, so it gets a folder of its own
    if is_admin()
        && std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none()
        && let Some(local) = data_folder()
    {
        // SAFETY: nothing else runs yet
        unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", local.join("app.blackdisk.desktop").join("admin")) };
    }
    true
}

pub fn reveal(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads this argument in its own way, so it is passed untouched.
    // A quote can't be part of a Windows path.
    std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map(|_| ()).map_err(|e| e.to_string())
}
