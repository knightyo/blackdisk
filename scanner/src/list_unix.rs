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
    pub(crate) inner: String,
    pub point: String,
}

#[cfg(not(target_os = "macos"))]
impl Mount {
    /// All of a drive, not just a folder of it.
    pub fn is_whole(&self) -> bool {
        self.inner == "/"
    }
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
    /// For the answers of macOS, which start at whole steps of 8 bytes
    #[cfg(target_os = "macos")]
    space: Vec<u64>,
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
        Self {
            place,
            #[cfg(target_os = "macos")]
            space: vec![0; 1 << 14],
        }
    }

    /// Returns false when the folder could not be opened.
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    pub fn each(&mut self, path: &[u8], mut f: impl FnMut(Entry)) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(opened) = self.many(path, &mut f) {
            return opened;
        }
        self.one_by_one(path, f)
    }

    fn one_by_one(&self, path: &[u8], mut f: impl FnMut(Entry)) -> bool {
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

    /// Asks macOS for everything in a folder with all sizes at once, instead of for each
    /// file. `None` when this drive can't do that.
    #[cfg(target_os = "macos")]
    fn many(&mut self, path: &[u8], f: &mut impl FnMut(Entry)) -> Option<bool> {
        use std::os::fd::AsRawFd;
        /// What to tell: name, drive, kind, number, trouble; whether something is mounted
        /// on a folder; how many names a file has and the space it takes
        const WANTED: [u32; 6] = [5, 0x8000_0000 | 0x2000_0000 | 0x0200_0000 | 1 | 2 | 8, 0, 4, 1 | 4, 0];
        unsafe extern "C" {
            fn getattrlistbulk(folder: i32, wanted: *const u32, space: *mut u64, len: usize, options: u64) -> i32;
        }
        let Ok(folder) = fs::File::open(OsStr::from_bytes(if path.is_empty() { b"/" } else { path })) else { return Some(false) };
        let mut first = true;
        loop {
            // SAFETY: `WANTED` has the layout of `attrlist` (two times 16 bits, of which the
            // second is zero, then five times 32), and it writes no more than the length.
            let count = unsafe { getattrlistbulk(folder.as_raw_fd(), WANTED.as_ptr(), self.space.as_mut_ptr(), self.space.len() * 8, 0) };
            if count <= 0 {
                return if count < 0 && first { None } else { Some(true) };
            }
            first = false;
            // SAFETY: the same memory, seen as plain bytes.
            let mut rest = unsafe { std::slice::from_raw_parts(self.space.as_ptr().cast::<u8>(), self.space.len() * 8) };
            for _ in 0..count {
                let len = u32::from_ne_bytes(rest.get(..4)?.try_into().ok()?) as usize;
                let one = rest.get(..len)?;
                rest = &rest[len..];
                let Some(e) = Told::read(one) else { continue };
                let dir = e.kind == 2;
                // What is mounted on a folder has another number than the folder itself
                let device = || if e.mounted { fs::symlink_metadata(OsStr::from_bytes(&[path, b"/", e.name].concat())).map_or(0, |m| m.dev()) } else { e.device };
                let id = if !dir && e.names > 1 { (e.id ^ e.device.rotate_left(40)) as i64 } else { 0 };
                f(Entry { name: e.name, size: e.size, id, dir, enter: dir && self.place.holds(device(), path, e.name) });
            }
        }
    }
}

/// What macOS tells about one thing in a folder.
#[cfg(target_os = "macos")]
struct Told<'a> {
    name: &'a [u8],
    device: u64,
    kind: u32,
    id: u64,
    mounted: bool,
    names: u32,
    size: u64,
}

#[cfg(target_os = "macos")]
impl<'a> Told<'a> {
    /// The parts come in a fixed order, but only those that could be told.
    fn read(b: &'a [u8]) -> Option<Self> {
        let number = |at: usize| Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?));
        let (common, folder, file) = (number(4)?, number(12)?, number(16)?);
        let mut at = 24;
        let mut take = |there: bool, bytes: usize| {
            let start = at;
            at += if there { bytes } else { 0 };
            there.then_some(start)
        };
        if let Some(at) = take(common & 0x2000_0000 != 0, 4)
            && number(at)? != 0
        {
            return None;
        }
        let name = take(common & 1 != 0, 8)?;
        let start = name.checked_add_signed(number(name)? as i32 as isize)?;
        // It ends with a zero, which is counted too
        let name = b.get(start..start + (number(name + 4)? as usize).checked_sub(1)?)?;
        let device = take(common & 2 != 0, 4).and_then(number).map_or(0, |d| d as i32 as u64);
        let kind = take(common & 8 != 0, 4).and_then(number)?;
        let long = |at: usize| Some(number(at)? as u64 | (number(at + 4)? as u64) << 32);
        let id = take(common & 0x0200_0000 != 0, 8).and_then(long).unwrap_or(0);
        let mounted = take(folder & 4 != 0, 4).and_then(number).is_some_and(|s| s & 1 != 0);
        let names = take(file & 1 != 0, 4).and_then(number).unwrap_or(1);
        let size = take(file & 4 != 0, 8).and_then(long).unwrap_or(0);
        Some(Self { name, device, kind, id, mounted, names, size })
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    /// The quick way has to say the same as asking about every file.
    #[test]
    fn both_ways_agree() {
        let place = Place::new("/");
        let mut lister = Lister::new(&place);
        let home = std::env::var("HOME").unwrap();
        let mut stack: Vec<Vec<u8>> = ["", "/dev", "/Applications", "/usr", "/private/var", "/Library", "/System/Library/CoreServices", "/System/Volumes", "/Volumes", &home].map(|p| p.as_bytes().to_vec()).to_vec();
        stack.reverse();
        let (mut seen, mut other, mut examples) = (0, 0, Vec::new());
        while let Some(path) = stack.pop() {
            if seen > 400_000 {
                break;
            }
            let mut all = [Vec::new(), Vec::new()];
            let keep = |to: &mut Vec<(Vec<u8>, u64, i64, bool, bool)>, e: Entry| to.push((e.name.to_vec(), if e.dir { 0 } else { e.size }, e.id, e.dir, e.enter));
            let a = lister.one_by_one(&path, |e| keep(&mut all[0], e));
            let b = lister.many(&path, &mut |e| keep(&mut all[1], e)).expect("possible here");
            assert_eq!(a, b, "{}", String::from_utf8_lossy(&path));
            let [mut slow, mut quick] = all;
            slow.sort();
            quick.sort();
            seen += slow.len();
            if slow != quick {
                let odd: Vec<_> = slow.iter().filter(|e| !quick.contains(e)).chain(quick.iter().filter(|e| !slow.contains(e))).collect();
                other += odd.len();
                examples.extend(odd.iter().take(4).map(|e| format!("{}/{} {:?}", String::from_utf8_lossy(&path), String::from_utf8_lossy(&e.0), (e.1, e.2, e.3, e.4))));
            }
            if !path.is_empty() {
                stack.extend(slow.iter().filter(|e| e.4).map(|e| [&path[..], b"/", &e.0].concat()));
            }
        }
        println!("{seen} things, {other} differences");
        examples.iter().take(30).for_each(|e| println!("    {e}"));
        // Something is always being written on a running Mac
        assert!(seen > 100_000 && other < 60);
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
