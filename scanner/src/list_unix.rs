//! Lists one folder on macOS and Linux, and knows which folders belong to another drive.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// File names are bytes here
pub type Unit = u8;

pub struct Entry<'a> {
    pub name: &'a [u8],
    /// Space taken on the disk, not the length of the file
    pub size: u64,
    /// Only set for a file that has more than one name
    pub id: i64,
    pub dir: bool,
    /// A real folder to look into
    pub enter: bool,
}

/// Where a scan starts, and where it stops: at the edge of the drive.
pub struct Place {
    /// Without links in it, so what is shown is what is really there
    pub root: String,
    pub path: Vec<u8>,
    devices: Vec<u64>,
    skip: HashSet<Vec<u8>>,
}

impl Place {
    pub fn new(root: &str) -> Self {
        let real = fs::canonicalize(root).unwrap_or_else(|_| root.into());
        let (mut devices, skip) = around(&real);
        devices.extend(fs::metadata(&real).map(|m| m.dev()));
        let mut path = real.as_os_str().as_bytes().to_vec();
        while path.last() == Some(&b'/') {
            path.pop();
        }
        Self { root: real.to_string_lossy().into_owned(), path, devices, skip }
    }

    fn holds(&self, device: u64, folder: &[u8], name: &[u8]) -> bool {
        self.devices.contains(&device) && (self.skip.is_empty() || !self.skip.contains(&[folder, b"/", name].concat()))
    }
}

/// macOS keeps the system and your files on two volumes that look like one. Your
/// files show up a second time below /System/Volumes.
#[cfg(target_os = "macos")]
fn around(real: &Path) -> (Vec<u64>, HashSet<Vec<u8>>) {
    if real != Path::new("/") {
        return Default::default();
    }
    (fs::metadata("/System/Volumes/Data").map(|m| m.dev()).into_iter().collect(), HashSet::from([b"/System/Volumes".to_vec()]))
}

/// Something mounted on Linux.
#[cfg(not(target_os = "macos"))]
pub struct Mount {
    /// Such as `/dev/sda2`
    pub source: String,
    pub kind: String,
    /// Which folder of the drive is shown, `/` for all of it
    inner: String,
    pub point: String,
}

#[cfg(not(target_os = "macos"))]
pub fn mounts() -> Vec<Mount> {
    read_mounts(&fs::read("/proc/self/mountinfo").map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default())
}

#[cfg(not(target_os = "macos"))]
fn read_mounts(text: &str) -> Vec<Mount> {
    // Spaces and the like are written as `\040`
    let plain = |s: &str| {
        let mut out = Vec::new();
        let mut rest = s.as_bytes();
        while let Some((&b, after)) = rest.split_first() {
            let code = (b == b'\\').then(|| std::str::from_utf8(after.get(..3)?).ok().and_then(|c| u8::from_str_radix(c, 8).ok())).flatten();
            out.push(code.unwrap_or(b));
            rest = if code.is_some() { &after[3..] } else { after };
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    let mut all: Vec<Mount> = Vec::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else { continue };
        let (left, right): (Vec<&str>, Vec<&str>) = (left.split(' ').collect(), right.split(' ').collect());
        let (Some(inner), Some(point), Some(kind), Some(source)) = (left.get(3), left.get(4), right.first(), right.get(1)) else { continue };
        let point = plain(point);
        // A later mount on the same folder hides the earlier one
        all.retain(|m| m.point != point);
        all.push(Mount { source: plain(source), kind: kind.to_string(), inner: plain(inner), point });
    }
    all
}

#[cfg(not(target_os = "macos"))]
fn around(real: &Path) -> (Vec<u64>, HashSet<Vec<u8>>) {
    let (join, skip) = sort_mounts(real, &mounts());
    (join.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.dev()).collect(), skip.into_iter().map(String::into_bytes).collect())
}

/// Which mounts below a folder are part of the same drive, and which are not. Fedora
/// and others put `/` and `/home` on one drive as two mounts. A folder of the drive
/// that is only shown a second time somewhere else would count twice.
#[cfg(not(target_os = "macos"))]
fn sort_mounts(real: &Path, all: &[Mount]) -> (Vec<String>, Vec<String>) {
    let (mut join, mut skip) = (Vec::new(), Vec::new());
    let Some(home) = all.iter().filter(|m| real.starts_with(&m.point)).max_by_key(|m| m.point.len()) else { return (join, skip) };
    let here = Path::new(&home.inner).join(real.strip_prefix(&home.point).unwrap_or(Path::new("")));
    let mut seen = vec![here.clone()];
    for m in all.iter().filter(|m| m.point != home.point && Path::new(&m.point).starts_with(real)) {
        let inner = Path::new(&m.inner);
        let same = m.source == home.source && m.source.starts_with('/');
        let own_place = inner.strip_prefix(&here).is_ok_and(|rest| real.join(rest) == Path::new(&m.point));
        if same && (own_place || !seen.iter().any(|s| inner.starts_with(s))) {
            seen.push(inner.into());
            join.push(m.point.clone());
        } else {
            skip.push(m.point.clone());
        }
    }
    (join, skip)
}

pub fn push_name(names: &mut Vec<u8>, name: &[u8]) {
    let text = String::from_utf8_lossy(name);
    names.extend_from_slice(&(text.len() as u16).to_le_bytes());
    names.extend_from_slice(text.as_bytes());
}

pub struct Lister<'a> {
    place: &'a Place,
}

impl<'a> Lister<'a> {
    pub fn new(place: &'a Place) -> Self {
        // Looking into a folder that is only in iCloud would download its contents list
        #[cfg(target_os = "macos")]
        {
            unsafe extern "C" {
                fn setiopolicy_np(kind: i32, scope: i32, policy: i32) -> i32;
            }
            // SAFETY: three numbers; "dataless files" (3), this thread (1), leave them (1).
            unsafe { setiopolicy_np(3, 1, 1) };
        }
        Self { place }
    }

    /// Returns false when the folder could not be opened.
    pub fn each(&mut self, path: &[u8], mut f: impl FnMut(Entry)) -> bool {
        let Ok(list) = fs::read_dir(OsStr::from_bytes(if path.is_empty() { b"/" } else { path })) else { return false };
        for entry in list {
            let Ok(entry) = entry else { break };
            // About the link itself, not what it points to
            let Ok(about) = entry.metadata() else { continue };
            let name = entry.file_name();
            let (name, dir) = (name.as_bytes(), about.is_dir());
            let id = if !dir && about.nlink() > 1 { (about.ino() ^ about.dev().rotate_left(40)) as i64 } else { 0 };
            f(Entry { name, size: about.blocks() * 512, id, dir, enter: dir && self.place.holds(about.dev(), path, name) });
        }
        true
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    fn sorted(root: &str, text: &str) -> (Vec<String>, Vec<String>) {
        sort_mounts(Path::new(root), &read_mounts(text))
    }

    #[test]
    fn a_drive_shown_twice_counts_once() {
        let ext4 = "22 1 8:2 / / rw shared:1 - ext4 /dev/sda2 rw\n23 22 0:5 / /proc rw - proc proc rw\n24 22 8:2 /home/me/x /mnt/my\\040x rw - ext4 /dev/sda2 rw\n25 22 8:17 / /data rw - ext4 /dev/sdb1 rw";
        let (join, skip) = sorted("/", ext4);
        assert!(join.is_empty());
        assert_eq!(skip, ["/proc", "/mnt/my x", "/data"]);
        // Seen from the second place, it is just a folder
        assert_eq!(sorted("/mnt/my x", ext4), (vec![], vec![]));
    }

    #[test]
    fn a_drive_in_two_halves_is_one_drive() {
        let btrfs = "30 1 0:30 /@ / rw - btrfs /dev/nvme0n1p3 rw\n31 30 0:31 /@home /home rw - btrfs /dev/nvme0n1p3 rw\n32 30 0:31 /@home/me/a /srv/a rw - btrfs /dev/nvme0n1p3 rw\n33 30 0:40 / /tmp rw - tmpfs tmpfs rw";
        assert_eq!(sorted("/", btrfs), (vec!["/home".into()], vec!["/srv/a".into(), "/tmp".into()]));
        assert_eq!(sorted("/home/me", btrfs), (vec![], vec![]));
        let nested = "30 1 0:30 / / rw - btrfs /dev/sda1 rw\n31 30 0:31 /home /home rw - btrfs /dev/sda1 rw";
        assert_eq!(sorted("/", nested).0, ["/home"]);
    }
}
