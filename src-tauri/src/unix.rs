//! What the app asks macOS and Linux: drives, access and the file manager.

use crate::Drive;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Your own folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute())
}

/// Where apps keep their own files.
pub fn data_folder() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home()?.join("Library/Application Support"));
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(home()?.join(".local/share")))
}

/// Size of a drive and what is free on it.
#[cfg(target_os = "macos")]
pub fn space(root: &str) -> Option<(u64, u64)> {
    let about = about(root)?;
    let block = about.f_bsize as u64;
    Some((about.f_blocks as u64 * block, about.f_bavail as u64 * block))
}

#[cfg(target_os = "macos")]
fn about(root: &str) -> Option<libc::statfs> {
    let path = CString::new(root).ok()?;
    // SAFETY: plain numbers and text, so all zeros is valid; both pointers outlive the call.
    unsafe {
        let mut about: libc::statfs = std::mem::zeroed();
        (libc::statfs(path.as_ptr(), &mut about) == 0).then_some(about)
    }
}

/// Size of a drive and what is free on it.
#[cfg(not(target_os = "macos"))]
pub fn space(root: &str) -> Option<(u64, u64)> {
    let path = CString::new(root).ok()?;
    // SAFETY: plain numbers, so all zeros is valid; both pointers outlive the call.
    let about = unsafe {
        let mut about: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut about) == 0).then_some(about)?
    };
    let block = about.f_frsize as u64;
    Some((about.f_blocks as u64 * block, about.f_bavail as u64 * block))
}

fn drive(root: &str, label: String) -> Option<Drive> {
    let (total, free) = space(root).filter(|s| s.0 > 0)?;
    Some(Drive { root: root.into(), label, total, free })
}

/// Everything in /Volumes that is really there. The drive the Mac started from is a
/// link in that folder, which is where its name comes from.
#[cfg(target_os = "macos")]
pub fn drives() -> Vec<Drive> {
    let (mut name, mut others) = (String::from("Macintosh HD"), Vec::new());
    for entry in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
        let (path, label) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if std::fs::read_link(&path).is_ok_and(|to| to == Path::new("/")) {
            name = label;
        } else if let Some(root) = path.to_str()
            // Network drives are left out, as on Windows
            && about(root).is_some_and(|a| a.f_flags & libc::MNT_LOCAL as u32 != 0 && is_mount(&a, root))
        {
            others.extend(drive(root, label));
        }
    }
    others.sort_by(|a: &Drive, b| a.root.cmp(&b.root));
    drive("/", name).into_iter().chain(others).collect()
}

#[cfg(target_os = "macos")]
fn is_mount(about: &libc::statfs, root: &str) -> bool {
    // SAFETY: the system ends this text with a zero.
    unsafe { std::ffi::CStr::from_ptr(about.f_mntonname.as_ptr()) }.to_bytes() == root.as_bytes()
}

/// `/` and every other drive. One drive that is mounted in several places is listed
/// once, because scanning the first place includes the others.
#[cfg(not(target_os = "macos"))]
pub fn drives() -> Vec<Drive> {
    let mut all = scanner::mounts();
    all.sort_by_key(|m| m.point.len());
    let mut seen: Vec<String> = all.iter().filter(|m| m.point == "/").map(|m| m.source.clone()).collect();
    let mut found: Vec<Drive> = drive("/", String::new()).into_iter().collect();
    for m in all {
        let inside = |folder: &str| m.point == folder || m.point.starts_with(&format!("{folder}/"));
        let system = ["/boot", "/efi", "/snap", "/etc", "/usr", "/var", "/nix"].iter().any(|s| inside(s)) || (inside("/run") && !inside("/run/media"));
        let real = m.source.starts_with("/dev/") || m.kind == "zfs";
        if !real || system || ["squashfs", "iso9660", "erofs"].contains(&m.kind.as_str()) || seen.contains(&m.source) || !Path::new(&m.point).is_dir() {
            continue;
        }
        seen.push(m.source);
        let label = Path::new(&m.point).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        found.extend(drive(&m.point, label));
    }
    found
}

/// A whole drive, not a folder on it.
pub fn is_drive(root: &str) -> bool {
    drives().iter().any(|d| d.root == root)
}

/// How many files to read at the same time. A Mac always has an SSD.
pub fn readers(_: &str) -> usize {
    if cfg!(target_os = "macos") { 4 } else { 2 }
}

/// Drives have a name in their path here, which is enough to tell them apart.
pub fn serial(_: &str) -> u32 {
    0
}

/// The app itself never runs with more rights here.
pub fn is_admin() -> bool {
    true
}

/// On a Mac, the page in System Settings that lets an app see everything. False,
/// because the app stays open. On Linux the next scan asks for the password.
pub fn ask_for_access() -> bool {
    #[cfg(target_os = "linux")]
    crate::helper::ask_again();
    if cfg!(target_os = "macos") {
        let _ = Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles").status();
    }
    false
}

/// Runs before the window opens. False when another copy takes over.
pub fn before_window() -> bool {
    // With NVIDIA's own driver, WebKit's way of sharing pictures can leave the window empty
    if Path::new("/proc/driver/nvidia").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: nothing else runs yet
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    true
}

/// A path the way links are written: everything unusual as `%20` and so on.
pub fn encoded(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn reveal(path: &str) -> Result<(), String> {
    let ran = |c: &mut Command| c.output().is_ok_and(|o| o.status.success());
    let shown = if cfg!(target_os = "macos") {
        ran(Command::new("open").arg("-R").arg(path))
    } else {
        // Most file managers can point at one file. The others open its folder
        ran(Command::new("dbus-send").args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"]).arg(format!("array:string:file://{}", encoded(path))).arg("string:"))
            || Path::new(path).parent().is_some_and(|folder| ran(Command::new("xdg-open").arg(folder)))
    };
    if shown { Ok(()) } else { Err("The file manager could not be opened.".into()) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_main_drive_is_listed() {
        let all = super::drives();
        println!("{:?}", all.iter().map(|d| (&d.root, &d.label, d.total >> 30, d.free >> 30)).collect::<Vec<_>>());
        assert!(all[0].root == "/" && all[0].total > all[0].free && all[0].free > 0);
        assert!(super::is_drive("/") && !super::is_drive("/usr"));
    }

    #[test]
    fn unusual_names_are_encoded() {
        assert_eq!(super::encoded("/a b/é,100%"), "/a%20b/%C3%A9%2C100%25");
    }
}
