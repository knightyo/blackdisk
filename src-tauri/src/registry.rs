//! Reads and writes the few things Blackdisk needs in the Windows registry.

use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW,
};
use windows_core::{HSTRING, PCWSTR, PWSTR};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Root {
    /// Only for the person who is signed in
    Mine,
    /// For everyone on this PC, which takes administrator rights to change
    Everyone,
}

impl Root {
    fn key(self) -> HKEY {
        match self {
            Root::Mine => HKEY_CURRENT_USER,
            Root::Everyone => HKEY_LOCAL_MACHINE,
        }
    }
}

/// A text. Windows fills in things like `%ProgramFiles%` by itself. The name "" is the
/// unnamed value of a key.
pub fn text(root: Root, path: &str, name: &str) -> Option<String> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut buffer = vec![0u16; 260];
    loop {
        let mut bytes = buffer.len() as u32 * 2;
        // SAFETY: the size given is that of the buffer, and everything outlives the call.
        let result = unsafe { RegGetValueW(root.key(), &path, &name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut bytes)) };
        if result == ERROR_MORE_DATA && buffer.len() < 1 << 16 {
            // The value may still grow in between
            buffer.resize(bytes as usize / 2 + 64, 0);
            continue;
        }
        if result != ERROR_SUCCESS {
            return None;
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        return Some(String::from_utf16_lossy(&buffer[..end]));
    }
}

pub fn number(root: Root, path: &str, name: &str) -> Option<u32> {
    let (mut value, mut bytes) = (0u32, 4u32);
    // SAFETY: the target is as large as told, and everything outlives the call.
    let result = unsafe { RegGetValueW(root.key(), &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut bytes)) };
    (result == ERROR_SUCCESS).then_some(value)
}

/// Names of the keys inside a key.
pub fn keys(root: Root, path: &str) -> Vec<String> {
    let mut key = HKEY::default();
    let mut all = Vec::new();
    // SAFETY: the key is closed below, and the length always starts as that of the buffer.
    unsafe {
        if RegOpenKeyExW(root.key(), &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return all;
        }
        let mut name = [0u16; 256];
        for i in 0.. {
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            all.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    all
}

/// Saves a text for the person who is signed in, and makes the key when needed.
pub fn save(path: &str, name: &str, value: &str) -> Result<(), String> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the size given is that of the text, and everything outlives the call.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr().cast()), wide.len() as u32 * 2) }.ok().map_err(|e| e.message())
}

pub fn forget(path: &str, name: &str) {
    // SAFETY: both texts outlive the call. That it isn't there is fine.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name)) };
}

/// Removes a key of the person who is signed in, with everything in it.
pub fn forget_key(path: &str) {
    let path = HSTRING::from(path);
    // SAFETY: the text outlives the call. That it isn't there is fine.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_comes_back() {
        let path = format!(r"Software\Blackdisk-test-{}", std::process::id());
        assert_eq!(text(Root::Mine, &path, "a"), None);
        let long = "é".repeat(700);
        save(&path, "a", &long).unwrap();
        save(&format!(r"{path}\inside\more"), "", "x").unwrap();
        assert_eq!(text(Root::Mine, &path, "a"), Some(long));
        assert_eq!(text(Root::Mine, &format!(r"{path}\inside\more"), ""), Some("x".into()));
        assert_eq!(keys(Root::Mine, &path), ["inside"]);
        forget(&path, "a");
        assert_eq!(text(Root::Mine, &path, "a"), None);
        forget_key(&path);
        assert!(keys(Root::Mine, &path).is_empty() && !keys(Root::Mine, "Software").iter().any(|k| path.ends_with(k)));
        assert!(!keys(Root::Everyone, r"Software\Microsoft\Windows\CurrentVersion\Uninstall").is_empty());
    }
}
