//! What may never be deleted from this app. Checked here, not only in the UI.

#[cfg(windows)]
pub use on_windows as is_protected;

#[cfg(unix)]
pub fn is_protected(path: &str) -> bool {
    static HOME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let home = HOME.get_or_init(|| crate::system::home().map(|h| std::fs::canonicalize(&h).unwrap_or(h).to_string_lossy().into_owned()).unwrap_or_default());
    on_unix(path, home, cfg!(target_os = "macos"))
}

pub fn on_windows(path: &str) -> bool {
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

/// Folders at the top of macOS and Linux that belong to the system with all that is in
/// them. What may go anyway is named in `on_unix`.
#[cfg(any(unix, test))]
const SYSTEM: &[&str] = &[
    "bin", "boot", "cores", "dev", "efi", "etc", "gnu", "home", "lib", "lib32", "lib64", "libx32", "library", "lost+found", "media", "mnt", "network", "nix", "ostree", "private", "proc", "root", "run", "sbin", "snap",
    "sys", "sysroot", "system", "users", "usr", "var", "volumes",
];

#[cfg(any(unix, test))]
fn on_unix(path: &str, home: &str, mac: bool) -> bool {
    let lower = path.trim_end_matches('/').to_ascii_lowercase();
    let home = home.trim_end_matches('/').to_ascii_lowercase();
    // Your own folder and those it is in, wherever that is
    if !home.is_empty() && (home == lower || home.starts_with(&format!("{lower}/"))) {
        return true;
    }
    let Some(rest) = lower.strip_prefix('/') else { return true };
    let mut parts: Vec<&str> = rest.split('/').collect();
    if parts.iter().any(|p| ["", ".", "..", ".trash", ".trashes", "lost+found"].contains(p) || p.starts_with(".trash-")) {
        return true;
    }
    // Two names for the same place
    if (mac && parts[0] == "private") || parts.starts_with(&["var", "home"]) {
        parts.remove(0);
    }
    match parts[..] {
        // At the top everything stays, and so do people's own folders and whole drives
        [] | [_] | ["home" | "users", _] => true,
        ["home" | "users", _, ref inner @ ..] => in_home(inner, mac),
        ["volumes" | "mnt", _] | ["media", _] | ["media", _, _] | ["run", "media", _] | ["run", "media", _, _] => true,
        ["volumes" | "mnt", _, ref inner @ ..] | ["media", _, _, ref inner @ ..] | ["run", "media", _, _, ref inner @ ..] => {
            // It may be the drive of another system
            SYSTEM.contains(&inner[0]) && !["users", "home"].contains(&inner[0]) || inner == ["home"] || on_windows(&format!(r"d:\{}", inner.join(r"\")))
        }
        ["tmp", ..] | ["var", "tmp", _, ..] | ["usr", "local", _, _, ..] => false,
        ["applications", "utilities" | "safari.app", ..] | ["opt", "homebrew"] => true,
        [top, ..] => SYSTEM.contains(&top),
    }
}

/// Folders that programs expect to be there stay, but what is in them may go.
#[cfg(any(unix, test))]
fn in_home(inner: &[&str], mac: bool) -> bool {
    match inner {
        // Keys and passwords
        [".ssh" | ".gnupg", ..] | [".local", "share", "keyrings", ..] | ["library", "keychains", ..] => true,
        [".local", "share", "trash", ..] => true,
        [".config" | ".local" | ".var"] | [".local", "share" | "state" | "bin"] | [".var", "app"] => true,
        ["library"] | ["library", _] => mac,
        ["library", "application support" | "containers" | "group containers", app] => mac && (app.starts_with("com.apple.") || app.starts_with("group.com.apple.")),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{on_unix, on_windows};

    #[test]
    fn windows_and_its_parents_stay() {
        for path in [
            r"C:\", "C:", r"C:\Windows", r"c:\windows\System32\kernel32.dll", r"C:\pagefile.sys", r"C:\Program Files", r"C:\Program Files (x86)\", r"C:\Users", r"C:\Users\me", r"C:\Users\me\AppData",
            r"C:\Users\me\AppData\Local", r"C:\Users\me\NTUSER.DAT", r"C:\ProgramData\Microsoft\Crypto", r"C:\Program Files\WindowsApps\x", r"D:\$RECYCLE.BIN\a", r"D:\", r"\\server\share\x", "",
        ] {
            assert!(on_windows(path), "{path}");
        }
    }

    #[test]
    fn own_files_can_go() {
        for path in [
            r"C:\Users\me\Downloads", r"C:\Users\me\Videos\a.mp4", r"C:\Games\Windows", r"C:\Program Files\Epic Games\Fortnite", r"C:\Users\me\AppData\Local\npm-cache", r"D:\Windows.old.zip", r"C:\code\boot",
        ] {
            assert!(!on_windows(path), "{path}");
        }
    }

    #[test]
    fn linux_and_its_parents_stay() {
        for path in [
            "", "/", "relative/x", "/usr", "/usr/bin/bash", "/usr/share/fonts", "/etc/fstab", "/boot/vmlinuz", "/var", "/var/lib/docker/x", "/var/log/syslog", "/swapfile", "/home", "/home/me", "/home/me/", "/home/other",
            "/home/me/.ssh/id_ed25519", "/home/me/.config", "/home/me/.local/share", "/home/me/.local/share/Trash/files/x", "/home/me/../../etc", "/home/me//x", "/var/home/me", "/data", "/mnt/usb", "/run/media/me/USB",
            "/run/media/me/USB/.Trash-1000/files/a", "/mnt/win/Windows/System32", "/mnt/win/Users/me", "/run/systemd/x", "/snap/firefox/1", "/tmp", "/var/tmp", "/usr/local/bin", "/srv", "/opt", "/root/x", "/mnt/disk/usr/lib",
            "/mnt/disk/home",
        ] {
            assert!(on_unix(path, "/home/me", false), "{path}");
        }
        assert!(on_unix("/data/people", "/data/people/me", false), "wherever your folder is");
    }

    #[test]
    fn own_files_can_go_on_linux() {
        for path in [
            "/home/me/Downloads", "/home/me/Videos/a.mp4", "/home/me/.cache/pip", "/home/me/.config/old-app", "/home/me/.local/share/Steam/steamapps", "/home/me/usr/bin", "/data/films/a.mkv", "/mnt/usb/film.mkv",
            "/run/media/me/USB/film.mkv", "/media/me/USB/film.mkv", "/opt/game", "/srv/x", "/tmp/x", "/var/tmp/x", "/usr/local/share/x", "/var/home/me/Downloads", "/mnt/win/Users/me/Downloads", "/home/me/Library",
        ] {
            assert!(!on_unix(path, "/home/me", false), "{path}");
        }
    }

    #[test]
    fn macos_and_its_parents_stay() {
        for path in [
            "/", "/System/Library/x", "/Library/Fonts/x", "/Applications", "/Applications/Safari.app", "/Applications/Utilities/Terminal.app", "/Users", "/Users/me", "/Users/Shared", "/Users/me/Library", "/Users/me/Library/Caches",
            "/Users/me/Library/Keychains/x", "/Users/me/Library/Containers/com.apple.mail", "/Users/me/.Trash/x", "/private/var/vm/swapfile0", "/private/etc/hosts", "/private/tmp", "/Volumes/USB", "/Volumes/USB/.Trashes/501/x",
            "/Volumes/Old Mac/System/x", "/Volumes/Old Mac/Users/me", "/opt/homebrew", "/bin/ls", "/private/var/folders/ab/x",
        ] {
            assert!(on_unix(path, "/Users/me", true), "{path}");
        }
    }

    #[test]
    fn own_files_can_go_on_macos() {
        for path in [
            "/Applications/Some Game.app", "/Users/me/Movies/a.mov", "/Users/me/Library/Caches/pip", "/Users/me/Library/Developer/Xcode/DerivedData", "/Users/me/Library/Application Support/Steam", "/Users/Shared/game", "/Volumes/USB/film.mov",
            "/private/tmp/x", "/Volumes/Old Mac/Users/me/Movies", "/opt/homebrew/Cellar/x",
        ] {
            assert!(!on_unix(path, "/Users/me", true), "{path}");
        }
    }
}
