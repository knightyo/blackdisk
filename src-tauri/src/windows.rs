//! What the app asks Windows: drives, administrator rights and Explorer.

use crate::Drive;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType, TokenElevationTypeLimited};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, IsUserAnAdmin, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteW, ShellWindows};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_SHOWNORMAL};
use windows_core::{BSTR, HSTRING, Interface, PCWSTR, w};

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

/// A drive inside the PC, not a USB stick.
pub fn is_built_in(root: &str) -> bool {
    // SAFETY: the text outlives the call. 3 = fixed
    unsafe { GetDriveTypeW(&HSTRING::from(root)) == 3 }
}

/// How many files to read at the same time: a disk that turns only gets slower from more
/// than one, and so may a drive that doesn't say what it is.
pub fn readers(path: &str) -> usize {
    let Some(drive) = path.get(..2).filter(|d| d.ends_with(':')) else { return 1 };
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let (mut answer, mut got) = (DEVICE_SEEK_PENALTY_DESCRIPTOR::default(), 0);
    // SAFETY: the sizes match both structs, and the handle is closed. Asking for no access
    // at all is enough for this question.
    let answered = unsafe {
        let Ok(device) = CreateFileW(&HSTRING::from(format!(r"\\.\{drive}")), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { return 1 };
        let answered = DeviceIoControl(device, IOCTL_STORAGE_QUERY_PROPERTY, Some((&raw const query).cast()), size_of_val(&query) as u32, Some((&raw mut answer).cast()), size_of_val(&answer) as u32, Some(&mut got), None);
        let _ = CloseHandle(device);
        answered.is_ok()
    };
    if answered && !answer.IncursSeekPenalty { 4 } else { 1 }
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
    // The folder it was opened with goes along
    let folder = crate::start_folder().map_or_else(String::new, |f| quoted(&f));
    // SAFETY: all strings are zero-terminated and outlive the call.
    let opened = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), &HSTRING::from(folder), PCWSTR::null(), SW_SHOWNORMAL) };
    // Values up to 32 mean it failed or the user said no
    opened.0 as usize > 32
}

/// A path as one argument: a `\` before the closing quote would swallow it.
pub fn quoted(path: &str) -> String {
    format!("\"{path}{}\"", if path.ends_with('\\') { "\\" } else { "" })
}

/// Starts another program. Without `keep_rights` it never gets the administrator rights
/// this app may have.
pub fn open(program: &str, args: &str, keep_rights: bool) -> Result<(), String> {
    if is_admin() && !keep_rights {
        let (program, args) = (program.to_string(), args.to_string());
        let opened = std::thread::spawn(move || {
            // SAFETY: paired with CoUninitialize on the same thread.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
            let opened = open_from_explorer(&program, &args);
            unsafe { CoUninitialize() };
            opened
        });
        return opened.join().map_err(|_| "Windows did not respond.".to_string())?.map_err(|e| e.message());
    }
    // SAFETY: all strings are zero-terminated and outlive the call.
    unsafe {
        let opened = ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(program), &HSTRING::from(args), PCWSTR::null(), SW_SHOWNORMAL);
        if opened.0 as usize > 32 {
            Ok(())
        } else if GetLastError() == ERROR_CANCELLED {
            Err("It was not started.".into())
        } else {
            Err("It can't be started.".into())
        }
    }
}

/// Lets Explorer start it, which has the normal rights of the person who is signed in.
fn open_from_explorer(program: &str, args: &str) -> windows_core::Result<()> {
    // SAFETY: plain COM calls on this thread; every pointer lives through its call.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut window = 0;
        let desktop = windows.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut window, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let explorer: IShellDispatch2 = background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        explorer.ShellExecute(&BSTR::from(program), &VARIANT::from(BSTR::from(args)), &VARIANT::default(), &VARIANT::default(), &VARIANT::from(SW_SHOWNORMAL.0))
    }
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

/// WebView2, which draws the window, gives memory back while the app isn't used.
/// Everything keeps running, and with the next click it takes what it needs again.
/// WebView2 can take the focus even while the window is minimized, so the event
/// alone doesn't decide. Also called after a scan, which fills the page again.
pub fn check_memory(window: &tauri::Window, focused: bool) {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static TURN: AtomicU32 = AtomicU32::new(0);

    let turn = TURN.fetch_add(1, SeqCst) + 1;
    if focused && !window.is_minimized().unwrap_or(false) {
        use_less_memory(window, false);
    }
    // Not for a quick look at another window, and a new page has to be drawn first
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if TURN.load(SeqCst) == turn {
            use_less_memory(&window, !in_front(&window));
        }
    });
}

fn in_front(window: &tauri::Window) -> bool {
    // SAFETY: no arguments, only asks which window is in front.
    let front = unsafe { GetForegroundWindow() };
    window.hwnd().is_ok_and(|own| own.0 == front.0) && !window.is_minimized().unwrap_or(false)
}

fn use_less_memory(window: &tauri::Window, less: bool) {
    use tauri::Manager;
    use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_19};
    use webview2_core::Interface;

    let Some(view) = window.app_handle().get_webview_window(window.label()) else { return };
    let _ = view.with_webview(move |view| {
        // SAFETY: plain calls on the thread of the window. Older versions of WebView2
        // don't know this one, and then nothing changes.
        unsafe {
            if let Ok(view) = view.controller().CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
                let _ = view.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                // It only cleans up at the moment this changes, so always from normal to low
                if less {
                    let _ = view.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                }
            }
        }
    });
}

pub fn reveal(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads this argument in its own way, so it is passed untouched.
    // A quote can't be part of a Windows path.
    std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs Explorer, which isn't there on every test machine"]
    fn explorer_starts_programs_for_us() {
        let base = std::env::temp_dir().join(format!("blackdisk test {}", std::process::id()));
        let (script, made) = (base.with_extension("vbs"), base.with_extension("txt"));
        std::fs::write(&script, format!("CreateObject(\"Scripting.FileSystemObject\").CreateTextFile \"{}\"", made.display())).unwrap();
        let args = super::quoted(script.to_str().unwrap());
        std::thread::spawn(move || {
            // SAFETY: a new thread that ends right after.
            unsafe { super::CoInitializeEx(None, super::COINIT_APARTMENTTHREADED) }.unwrap();
            super::open_from_explorer("wscript.exe", &args).unwrap();
        })
        .join()
        .unwrap();
        let there = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            made.exists()
        });
        let _ = (std::fs::remove_file(&script), std::fs::remove_file(&made));
        assert!(there);
    }

    #[test]
    fn drives_say_how_they_want_to_be_read() {
        println!("C: is read by {}", super::readers(r"C:\Users"));
        assert_eq!(super::readers(r"\\server\share"), 1);
        assert!(super::is_built_in("C:\\"));
    }
}
