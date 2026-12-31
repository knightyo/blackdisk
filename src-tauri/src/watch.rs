//! Warns when a drive is almost full. This is a second, tiny copy of the app without a
//! window: it looks at the free space every ten minutes and sleeps in between. It only
//! exists when someone turned it on.

use crate::registry::{Root, forget, save, text};
use crate::{history, system};
use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW, LoadIconW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_LBUTTONUP, WM_TIMER, WNDCLASSW,
};
use windows_core::{HSTRING, PCWSTR, w};

/// Starts this copy, see `main`.
pub const FLAG: &str = "--watch";
const CLASS: PCWSTR = w!("BlackdiskWatch");
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The uninstaller of the app removes what is saved under this name
const NAME: &str = "Blackdisk";
const WARNED: &str = r"Software\Blackdisk\Warned";
const EVERY: u32 = 10 * 60 * 1000;
const WEEK: u64 = 7 * 24 * 3600;
const GB: u64 = 1 << 30;
const FROM_TRAY: u32 = WM_APP + 1;

thread_local! {
    /// The drive the message on screen is about
    static ABOUT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Less than a tenth is free, or less than 20 GB on a large drive.
fn is_low(total: u64, free: u64) -> bool {
    free < (total / 10).min(20 * GB)
}

/// It has to become clearly better before it can be low again.
fn is_fine(total: u64, free: u64) -> bool {
    free > (total / 10).min(20 * GB) / 4 * 5
}

pub fn is_on() -> bool {
    text(Root::Mine, RUN, NAME).is_some()
}

pub fn turn(on: bool) -> Result<(), String> {
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        save(RUN, NAME, &format!("\"{}\" {FLAG}", exe.display()))?;
        start();
    } else {
        forget(RUN, NAME);
        // SAFETY: only asks a window of this app to close. If that isn't allowed, it
        // sees by itself within ten minutes that it was turned off.
        unsafe {
            if let Ok(window) = FindWindowW(CLASS, None) {
                let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    Ok(())
}

/// Starts the copy when it should be there. A second one ends right away.
pub fn start() {
    if is_on()
        && let Some(exe) = std::env::current_exe().ok().and_then(|e| e.to_str().map(String::from))
        // SAFETY: only looks for a window.
        && unsafe { FindWindowW(CLASS, None) }.is_err()
    {
        let _ = system::open(&exe, FLAG, false);
    }
}

/// Everything this copy does. Comes back when it was turned off.
pub fn run() {
    // SAFETY: plain window calls on one thread; every pointer lives through its call.
    unsafe {
        let _only = CreateMutexW(None, false, w!("BlackdiskWatch"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let Ok(window) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!("Blackdisk"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(module.into()), None) else { return };
        // Signing in is busy enough already
        SetTimer(Some(window), 1, 60_000, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows hands over its own window.
    unsafe {
        match message {
            WM_TIMER => {
                SetTimer(Some(window), 1, EVERY, None);
                if is_on() { check(window) } else { drop(DestroyWindow(window)) }
            }
            FROM_TRAY if [NIN_BALLOONUSERCLICK, WM_LBUTTONUP].contains(&(l.0 as u32)) => {
                hide(window);
                if let Some(drive) = ABOUT.take()
                    && let Ok(exe) = std::env::current_exe()
                {
                    let _ = std::process::Command::new(exe).raw_arg(system::quoted(&drive)).spawn();
                }
            }
            FROM_TRAY if [NIN_BALLOONTIMEOUT, NIN_BALLOONHIDE].contains(&(l.0 as u32)) => hide(window),
            WM_DESTROY => {
                hide(window);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(window, message, w, l),
        }
    }
    LRESULT(0)
}

fn check(window: HWND) {
    for drive in system::drives() {
        let name = &drive.root[..1];
        let warned = text(Root::Mine, WARNED, name).and_then(|t| t.parse::<u64>().ok());
        if is_fine(drive.total, drive.free) {
            if warned.is_some() {
                forget(WARNED, name);
            }
        } else if is_low(drive.total, drive.free) && system::is_built_in(&drive.root) && warned.is_none_or(|at| history::now().saturating_sub(at) > WEEK) {
            // Before the desktop is there, it is tried again later
            if show(window, &drive) {
                let _ = save(WARNED, name, &history::now().to_string());
            }
            return; // one message at a time, the next drive is up in ten minutes
        }
    }
}

fn gigabytes(bytes: u64) -> String {
    let gb = bytes as f64 / GB as f64;
    if gb < 10.0 { format!("{gb:.1} GB") } else { format!("{gb:.0} GB") }
}

fn message(drive: &crate::Drive) -> (String, String) {
    let label = if drive.label.is_empty() { "Local disk" } else { &drive.label };
    (format!("{label} ({}) is almost full", &drive.root[..2]), format!("{} of {} is free. Click to see what fills it.", gigabytes(drive.free), gigabytes(drive.total)))
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

/// Windows needs an icon next to the clock for this, which goes away with the message.
fn show(window: HWND, drive: &crate::Drive) -> bool {
    let (title, info) = message(drive);
    let mut data = data(window);
    data.uFlags = NIF_ICON | NIF_INFO | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = FROM_TRAY;
    data.dwInfoFlags = NIIF_WARNING;
    fill(&mut data.szInfoTitle, &title);
    fill(&mut data.szInfo, &info);
    fill(&mut data.szTip, "Blackdisk");
    ABOUT.set(Some(drive.root.clone()));
    // SAFETY: the struct carries its own size and outlives the calls. The number is that of
    // the icon Tauri puts into the app.
    unsafe {
        if let Ok(module) = GetModuleHandleW(None) {
            data.hIcon = LoadIconW(Some(module.into()), PCWSTR(32512 as *const u16)).unwrap_or_default();
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    }
}

fn hide(window: HWND) {
    // SAFETY: as above.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
}

/// Copies a text, cut off where it doesn't fit, with a zero at the end.
fn fill(target: &mut [u16], text: &str) {
    let text = HSTRING::from(text);
    let len = text.len().min(target.len() - 1);
    target[..len].copy_from_slice(&text[..len]);
    target[len] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_nearly_full_drive_is_low() {
        assert!(is_low(1000 * GB, 19 * GB) && !is_low(1000 * GB, 21 * GB));
        assert!(is_low(100 * GB, 9 * GB) && !is_low(100 * GB, 11 * GB));
        // In between nothing changes, so it can't go back and forth
        assert!(!is_fine(1000 * GB, 22 * GB) && is_fine(1000 * GB, 26 * GB));
        assert!(!is_low(0, 0));
    }

    #[test]
    #[ignore = "shows a message on the screen for a moment"]
    fn windows_takes_the_message() {
        let drive = crate::Drive { root: "Z:\\".into(), label: "Only a test".into(), total: 100 * GB, free: 2 * GB };
        // SAFETY: a plain hidden window on this thread.
        let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("test"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None) }.unwrap();
        assert!(show(window, &drive));
        std::thread::sleep(std::time::Duration::from_millis(500));
        hide(window);
        let _ = unsafe { DestroyWindow(window) };
    }

    #[test]
    fn the_message_says_which_drive() {
        let drive = crate::Drive { root: "C:\\".into(), label: String::new(), total: 931 * GB, free: 18 * GB + GB / 2 };
        assert_eq!(message(&drive), ("Local disk (C:) is almost full".into(), "18 GB of 931 GB is free. Click to see what fills it.".into()));
        assert_eq!((system::quoted("C:\\"), system::quoted(r"D:\a b")), ("\"C:\\\\\"".into(), "\"D:\\a b\"".into()));
        let mut short = [7u16; 4];
        fill(&mut short, "abcdef");
        assert_eq!(short, [97, 98, 99, 0]);
    }
}
