//! What may never be deleted from this app. Checked here, not only in the UI.

pub fn is_protected(path: &str) -> bool {
    let lower = path.trim_end_matches('\\').to_ascii_lowercase();
    // Without the drive: `c:\users\me` becomes ["users", "me"]
    let Some((drive, rest)) = lower.split_once('\\') else { return true };
    if drive.len() != 2 || !drive.ends_with(':') {
        return true; // only plain drive paths are understood here
    }
    let parts: Vec<&str> = rest.split('\\').collect();
    match parts[..] {
        // Everything inside belongs to Windows
        ["windows" | "$recycle.bin" | "system volume information" | "recovery" | "boot" | "efi" | "$winreagent" | "config.msi" | "documents and settings", ..] => true,
        ["programdata", "microsoft", ..] | ["program files", "windowsapps", ..] => true,
        ["pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "bootmgr" | "bootnxt" | "dumpstack.log" | "dumpstack.log.tmp"] => true,
        // The folder itself has to stay; things inside it may go
        ["program files" | "program files (x86)" | "programdata" | "users"] => true,
        ["program files" | "program files (x86)", "common files"] => true,
        ["users", _] | ["users", _, "appdata"] | ["users", _, "appdata", "local" | "locallow" | "roaming"] => true,
        ["users", _, "appdata", "local", "microsoft" | "packages"] | ["users", _, "appdata", "roaming", "microsoft"] => true,
        ["users", _, file] => file.starts_with("ntuser."),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_protected;

    #[test]
    fn windows_and_its_parents_stay() {
        for path in [
            r"C:\", "C:", r"C:\Windows", r"c:\windows\System32\kernel32.dll", r"C:\pagefile.sys", r"C:\Program Files", r"C:\Program Files (x86)\", r"C:\Users", r"C:\Users\me", r"C:\Users\me\AppData",
            r"C:\Users\me\AppData\Local", r"C:\Users\me\NTUSER.DAT", r"C:\ProgramData\Microsoft\Crypto", r"C:\Program Files\WindowsApps\x", r"D:\$RECYCLE.BIN\a", r"D:\", r"\\server\share\x", "",
        ] {
            assert!(is_protected(path), "{path}");
        }
    }

    #[test]
    fn own_files_can_go() {
        for path in [
            r"C:\Users\me\Downloads", r"C:\Users\me\Videos\a.mp4", r"C:\Games\Windows", r"C:\Program Files\Epic Games\Fortnite", r"C:\Users\me\AppData\Local\npm-cache", r"D:\Windows.old.zip", r"C:\code\boot",
        ] {
            assert!(!is_protected(path), "{path}");
        }
    }
}
