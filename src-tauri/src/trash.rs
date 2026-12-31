//! Moves things to the Trash of macOS or Linux and back. Things are only ever moved
//! within their own drive, never copied. Only `empty` deletes for good.

use crate::system::home;
use scanner::Tree;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

type Answer<T> = Result<T, &'static str>;

/// One Trash. Every drive can have its own.
struct Can {
    /// Where the things are
    files: PathBuf,
    /// Notes about where they came from, on Linux
    notes: Option<PathBuf>,
    /// Paths in the notes start here. Nothing for the Trash in your own folder
    top: Option<PathBuf>,
}

fn user() -> u32 {
    // SAFETY: no arguments, can't fail.
    unsafe { libc::getuid() }
}

/// A real folder that belongs to this account. A link could lead anywhere.
fn is_own(folder: &Path) -> bool {
    fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && m.uid() == user())
}

/// Every Trash of this account that is there.
fn cans() -> Vec<Can> {
    let mut all = Vec::new();
    let drives = crate::system::drives();
    if cfg!(target_os = "macos") {
        all.extend(home().map(|h| Can { files: h.join(".Trash"), notes: None, top: None }));
        all.extend(drives.iter().filter(|d| d.root != "/").map(|d| Can { files: Path::new(&d.root).join(format!(".Trashes/{}", user())), notes: None, top: None }));
    } else {
        all.extend(crate::system::data_folder().map(|d| linux_can(&d.join("Trash"), None)));
        for d in &drives {
            let top = Path::new(&d.root);
            for name in [format!(".Trash/{}", user()), format!(".Trash-{}", user())] {
                all.push(linux_can(&top.join(name), Some(top)));
            }
        }
    }
    all.retain(|c| is_own(&c.files));
    all
}

fn linux_can(folder: &Path, top: Option<&Path>) -> Can {
    Can { files: folder.join("files"), notes: Some(folder.join("info")), top: top.map(Path::to_path_buf) }
}

/// What is in it, without the file where Finder keeps its window settings.
fn things(can: &Can) -> Vec<PathBuf> {
    fs::read_dir(&can.files).into_iter().flatten().flatten().filter(|e| e.file_name() != ".DS_Store").map(|e| e.path()).collect()
}

/// macOS keeps apps out of the Trash until they get full disk access. Moving things
/// there always works.
pub fn is_closed() -> bool {
    cfg!(target_os = "macos") && home().is_some_and(|h| fs::read_dir(h.join(".Trash")).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied))
}

/// How many things are in the Trash of all drives, and their size.
pub fn content() -> (u64, u64) {
    let mut sum = (0, 0);
    for can in cans() {
        let count = things(&can).len() as u64;
        if count > 0 {
            sum.0 += count;
            sum.1 += can.files.to_str().and_then(|f| scanner::scan_with(f, &Default::default(), 4)).map_or(0, |t| t.size(0));
        }
    }
    sum
}

/// Bytes in the Trash. All drives count, because it can't be told apart cheaply.
pub fn bytes_on(_path: &str) -> u64 {
    content().1
}

/// Deletes what is in the Trash of all drives for good. Returns the bytes freed.
pub fn empty() -> Answer<u64> {
    let (count, before) = content();
    if count == 0 {
        return Ok(0);
    }
    for can in cans() {
        for thing in things(&can) {
            // About the thing itself: a link is removed, not what it points to
            let gone = match fs::symlink_metadata(&thing) {
                Ok(m) if m.is_dir() => fs::remove_dir_all(&thing),
                _ => fs::remove_file(&thing),
            };
            if gone.is_ok() {
                forget_note(&can, &thing);
            }
        }
    }
    let (left, after) = content();
    if left >= count { Err("The Trash could not be emptied.") } else { Ok(before.saturating_sub(after)) }
}

fn note_of(can: &Can, thing: &Path) -> Option<PathBuf> {
    let mut name = thing.file_name()?.to_os_string();
    name.push(".trashinfo");
    Some(can.notes.as_ref()?.join(name))
}

fn forget_note(can: &Can, thing: &Path) {
    if let Some(note) = note_of(can, thing) {
        let _ = fs::remove_file(note);
    }
}

/// Moves each path to the Trash. For every path: where it landed, or why not.
pub fn recycle(paths: Vec<String>) -> Vec<Answer<String>> {
    paths
        .iter()
        .map(|p| {
            let about = fs::symlink_metadata(p).map_err(|e| why(&e))?;
            recycle_one(p, about.dev())
        })
        .collect()
}

fn why(e: &std::io::Error) -> &'static str {
    match e.kind() {
        ErrorKind::NotFound => "is already gone",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "can't be moved with your rights",
        ErrorKind::CrossesDevices => "can't be moved to the Trash of its drive",
        ErrorKind::ResourceBusy => "is in use",
        _ => "could not be moved to the Trash",
    }
}

#[cfg(target_os = "macos")]
#[allow(unused_unsafe)]
fn recycle_one(path: &str, _: u64) -> Answer<String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let mut landed = None;
    // SAFETY: plain calls with objects that outlive them.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, Some(&mut landed)).map_err(|e| match e.code() {
            4 | 260 => "is already gone",
            257 | 513 | 642 => "can't be moved with your rights",
            3328 => "is on a drive without a Trash",
            _ => "could not be moved to the Trash",
        })?;
        landed.and_then(|u| u.path()).map(|p| p.to_string()).ok_or("was moved, but can't be undone from here")
    }
}

/// Follows the rules that Linux desktops agreed on, so every file manager can also
/// put it back: https://specifications.freedesktop.org/trash-spec/latest/
#[cfg(not(target_os = "macos"))]
fn recycle_one(path: &str, device: u64) -> Answer<String> {
    use std::io::Write;
    let path = Path::new(path);
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return Err("is a drive of its own and stays") };
    if fs::metadata(folder).map_err(|e| why(&e))?.dev() != device {
        return Err("is a drive of its own and stays");
    }
    let can = can_for(folder, device)?;
    let notes = can.notes.as_ref().ok_or("could not be moved to the Trash")?;
    let from = can.top.as_ref().and_then(|t| path.strip_prefix(t).ok()).unwrap_or(path);
    let text = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", crate::system::encoded(&from.to_string_lossy()), clock());
    for i in 1..10_000 {
        let mut free = name.to_os_string();
        if i > 1 {
            free.push(format!(".{i}"));
        }
        let landed = can.files.join(&free);
        if fs::symlink_metadata(&landed).is_ok() {
            continue;
        }
        free.push(".trashinfo");
        let note = notes.join(free);
        // Whoever makes the note first has the name
        let mut file = match fs::File::create_new(&note) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(why(&e)),
        };
        return match file.write_all(text.as_bytes()).and_then(|()| fs::rename(path, &landed)) {
            Ok(()) => Ok(landed.to_string_lossy().into_owned()),
            Err(e) => {
                let _ = fs::remove_file(note);
                Err(why(&e))
            }
        };
    }
    Err("could not be moved to the Trash")
}

/// The Trash on the same drive as this folder, made when it isn't there yet.
#[cfg(not(target_os = "macos"))]
fn can_for(folder: &Path, device: u64) -> Answer<Can> {
    use std::os::unix::fs::DirBuilderExt;
    let make = |can: Can| {
        for part in [Some(&can.files), can.notes.as_ref()].into_iter().flatten() {
            // Only for this account, others have nothing to do with it
            fs::DirBuilder::new().recursive(true).mode(0o700).create(part).map_err(|e| why(&e))?;
            if !is_own(part) {
                return Err("can't be moved, its Trash belongs to someone else");
            }
        }
        // Moving to another drive would mean copying and deleting
        if fs::metadata(&can.files).is_ok_and(|m| m.dev() == device) { Ok(can) } else { Err("can't be moved to the Trash of its drive") }
    };
    let on_it = |p: &Path| fs::metadata(p).is_ok_and(|m| m.dev() == device);
    if let Some(data) = crate::system::data_folder().filter(|d| on_it(d) || home().is_some_and(|h| !d.exists() && on_it(&h)))
        && let Ok(can) = make(linux_can(&data.join("Trash"), None))
    {
        return Ok(can);
    }
    let mut top = folder;
    while let Some(up) = top.parent().filter(|up| on_it(up)) {
        top = up;
    }
    // A shared folder that the owner of this computer has set up, if it is safe to use
    let shared = top.join(".Trash");
    if fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0)
        && let Ok(can) = make(linux_can(&shared.join(user().to_string()), Some(top)))
    {
        return Ok(can);
    }
    make(linux_can(&top.join(format!(".Trash-{}", user())), Some(top)))
}

/// The local time as `2026-12-30T14:20:00`.
#[cfg(not(target_os = "macos"))]
fn clock() -> String {
    let now = crate::history::now() as libc::time_t;
    // SAFETY: plain numbers, so all zeros is valid; both pointers outlive the call.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut t);
        t
    };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

/// Puts an item back where it was.
pub fn put_back(landed: &str, original: &str) -> Answer<()> {
    if fs::symlink_metadata(original).is_ok() {
        return Err("something with that name is there again");
    }
    let thing = Path::new(landed);
    if fs::symlink_metadata(thing).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return Err("is no longer in the Trash");
    }
    if let Err(e) = fs::rename(thing, original) {
        #[cfg(target_os = "macos")]
        if e.kind() == ErrorKind::PermissionDenied {
            return ask_finder(landed, original);
        }
        let _ = e;
        return Err("could not be put back, it is still in the Trash");
    }
    if let Some(can) = thing.parent().filter(|_| cfg!(not(target_os = "macos"))).and_then(Path::parent) {
        forget_note(&linux_can(can, None), thing);
    }
    Ok(())
}

/// Finder may take things out of the Trash when we may not. macOS asks once whether
/// this app may use Finder.
#[cfg(target_os = "macos")]
fn ask_finder(landed: &str, original: &str) -> Answer<()> {
    // The paths are handed over as they are, so nothing in a name can be run. Finder has
    // words of its own, like "back", that can't be used as a name here
    const SCRIPT: &str = "on run argv
        set thing to POSIX file (item 1 of argv)
        set there to POSIX file (item 2 of argv)
        tell application \"Finder\"
            set moved to move thing to there
            if (item 3 of argv) is not \"\" then set name of moved to (item 3 of argv)
        end tell
    end run";
    let (from, to) = (Path::new(landed), Path::new(original));
    let folder = to.parent().and_then(Path::to_str).unwrap_or("/");
    // The Trash gives a second thing with the same name another one. Finder writes : as /
    let name = to.file_name().filter(|n| Some(*n) != from.file_name()).map(|n| n.to_string_lossy().replace(':', "/")).unwrap_or_default();
    let ran = std::process::Command::new("/usr/bin/osascript").args(["-e", SCRIPT, landed, folder, &name]).output();
    #[cfg(test)]
    println!("Finder: {ran:?}");
    if ran.is_ok_and(|o| o.status.success()) && fs::symlink_metadata(to).is_ok() {
        Ok(())
    } else {
        Err("could not be put back from here. Open the Trash, right-click it and choose Put Back")
    }
}

/// The Trash has no limit here.
pub fn capacity(_: &str) -> Option<u64> {
    None
}

/// The Trash folders that are part of a scan.
pub fn places(tree: &Tree) -> Vec<u32> {
    cans().iter().filter_map(|c| tree.find(fs::canonicalize(&c.files).ok()?.to_str()?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In your own folder, because the temp folder can be a drive without a Trash
    fn place(name: &str) -> PathBuf {
        let dir = home().unwrap().join(format!("blackdisk-test-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn goes_to_the_trash_and_comes_back() {
        let dir = place("bin");
        fs::create_dir_all(dir.join("keep é/inner")).unwrap();
        fs::write(dir.join("keep é/inner/note.txt"), "still here").unwrap();
        let path = dir.join("keep é").to_str().unwrap().to_string();
        let landed = recycle(vec![path.clone(), format!("{path}-missing")]);
        assert_eq!(landed[1], Err("is already gone"));
        let landed = landed[0].as_ref().unwrap();
        assert!(!Path::new(&path).exists() && Path::new(landed).exists() && landed.contains("Trash"), "{landed}");
        #[cfg(target_os = "linux")]
        {
            let note = landed.replace("/files/", "/info/") + ".trashinfo";
            let text = fs::read_to_string(&note).unwrap();
            assert!(text.contains(&format!("Path={}", crate::system::encoded(&path))), "{text}");
            // The same name again gets another place
            fs::write(&path, "second").unwrap();
            let second = recycle(vec![path.clone()]).remove(0).unwrap();
            assert!(second.ends_with(".2"), "{second}");
            assert_eq!(fs::read_to_string(&second).unwrap(), "second");
            put_back(&second, &path).unwrap();
            fs::remove_file(&path).unwrap();
            put_back(landed, &path).unwrap();
            assert!(!Path::new(&note).exists(), "the note is gone too");
        }
        #[cfg(target_os = "macos")]
        put_back(landed, &path).unwrap();
        assert_eq!(fs::read_to_string(dir.join("keep é/inner/note.txt")).unwrap(), "still here");
        assert!(put_back(landed, &path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_link_goes_not_what_it_points_to() {
        let dir = place("link");
        fs::write(dir.join("real.txt"), "stays").unwrap();
        std::os::unix::fs::symlink(dir.join("real.txt"), dir.join("link")).unwrap();
        let link = dir.join("link").to_str().unwrap().to_string();
        let landed = recycle(vec![link.clone()]).remove(0).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        assert_eq!(fs::read_to_string(dir.join("real.txt")).unwrap(), "stays");
        put_back(&landed, &link).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Needs a screen and the right to use Finder: cargo test finder -- --ignored
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses Finder"]
    fn finder_puts_it_back() {
        let dir = place("finder");
        let path = dir.join("a \"film\" é.txt").to_str().unwrap().to_string();
        fs::write(&path, "first").unwrap();
        let first = recycle(vec![path.clone()]).remove(0).unwrap();
        fs::write(&path, "second").unwrap();
        let second = recycle(vec![path.clone()]).remove(0).unwrap();
        assert_ne!(first, second);
        // The second one got another name in the Trash
        assert_eq!(ask_finder(&second, &path), Ok(()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        fs::remove_file(&path).unwrap();
        assert_eq!(ask_finder(&first, &path), Ok(()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert!(ask_finder(&first, &dir.join("other").to_str().unwrap()).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Deletes for good, so it only runs when asked for, and only on its own file:
    /// cargo test empties -- --ignored
    #[test]
    #[ignore = "empties the Trash"]
    fn empties_the_trash() {
        assert_eq!(content().0, 0, "there are things in the Trash, so this test won't touch it");
        let dir = place("empty");
        fs::create_dir_all(dir.join("big/deep")).unwrap();
        fs::write(dir.join("big/deep/a.bin"), vec![1; 3 << 20]).unwrap();
        let landed = recycle(vec![dir.join("big").to_str().unwrap().to_string()]).remove(0).unwrap();
        let (count, bytes) = content();
        assert!(count == 1 && (3 << 20..4 << 20).contains(&bytes), "{count} things, {bytes} bytes");
        assert_eq!(empty(), Ok(bytes));
        assert!(!Path::new(&landed).exists() && content() == (0, 0));
        assert_eq!(empty(), Ok(0));
        fs::remove_dir_all(dir).unwrap();
    }
}
