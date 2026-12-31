//! Reads a drive or folder into a compact in-memory tree.
//!
//! Every file costs 16 bytes plus its name. The entries of a folder sit next to
//! each other, so a folder only needs to know where its block starts.

#[cfg(any(all(unix, not(target_os = "macos")), test))]
mod ext4;
#[cfg_attr(unix, path = "list_unix.rs")]
mod list;
#[cfg(windows)]
mod mft;
mod send;
mod snapshot;
mod tree;
mod twins;

#[cfg(all(unix, not(target_os = "macos")))]
pub use ext4::{is_fast, scan as scan_fast};
#[cfg(all(unix, not(target_os = "macos")))]
pub use list::{Mount, mounts};
#[cfg(windows)]
pub use mft::{scan as scan_fast, scan_volume};
pub use send::{receive, send, send_progress};
pub use snapshot::{Changes, Grown, Snapshot, WORTH};
pub use tree::{NONE, Removed, Tree};
pub use twins::{Search, Twin, twins};

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};
use list::Unit;
use tree::{Dir, Node};

/// Between the parts of a path: `\` on Windows, `/` elsewhere
pub const SEP: char = std::path::MAIN_SEPARATOR;

/// Apple keeps the list of all files on a Mac to itself.
#[cfg(target_os = "macos")]
pub fn scan_fast(_: &str, _: &Progress) -> Option<Tree> {
    None
}
#[cfg(target_os = "macos")]
pub fn scan_volume(_: &str, _: &str, _: &Progress) -> Option<Tree> {
    None
}
#[cfg(all(unix, not(target_os = "macos")))]
pub fn scan_volume(device: &str, root: &str, progress: &Progress) -> Option<Tree> {
    ext4::scan_volume(device, root, &[], progress)
}

/// Set on links to somewhere else (junctions, symlinks). Following them would
/// count files twice. Cloud folders such as OneDrive don't have it.
#[cfg(windows)]
const NAME_SURROGATE: u32 = 0x2000_0000;

/// Shared with the UI while a scan runs.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

struct Task {
    path: Vec<Unit>,
    dir: u32,
}

struct Shared {
    tree: Tree,
    queue: Vec<Task>,
    busy: usize,
    /// (file id, rank, node) of every file, to find those with several names
    ids: Vec<(i64, u32, u32)>,
}

/// Scans `root` (for example `C:\`, `D:\Games` or `/home`). Returns `None` when cancelled.
/// A whole drive goes the fast way when that is possible, see `mft.rs` and `ext4.rs`.
pub fn scan(root: &str, progress: &Progress) -> Option<Tree> {
    if let Some(tree) = scan_fast(root, progress) {
        return Some(tree);
    }
    progress.files.store(0, Relaxed);
    progress.bytes.store(0, Relaxed);
    // The readers mostly wait for the disk, so many of them cost little CPU
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(4, 16);
    scan_with(root, progress, threads)
}

pub fn scan_with(root: &str, progress: &Progress, threads: usize) -> Option<Tree> {
    let mut place = list::Place::new(root);
    let path = std::mem::take(&mut place.path);
    let shared = Mutex::new(Shared {
        tree: Tree::new(&place.root),
        queue: vec![Task { path, dir: 0 }],
        busy: 0,
        ids: Vec::new(),
    });
    let wake = Condvar::new();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| work(&place, &shared, &wake, progress));
        }
    });
    if progress.cancel.load(Relaxed) {
        return None;
    }

    let Shared { mut tree, ids, .. } = shared.into_inner().unwrap();
    count_once(&mut tree, ids);
    tree.finish();
    Some(tree)
}

/// A hard-linked file takes up space once, so only one name keeps the size: the one with
/// the lowest rank, or every scan would give it to another folder. Takes (file id, rank, node).
fn count_once(tree: &mut Tree, mut ids: Vec<(i64, u32, u32)>) {
    ids.sort_unstable();
    for pair in ids.windows(2) {
        if pair[0].0 == pair[1].0 {
            tree.nodes[pair[1].2 as usize].size = 0;
        }
    }
}

fn hash<T: Copy + Into<u32>>(start: u32, text: &[T]) -> u32 {
    text.iter().fold(start, |h, &c| (h ^ c.into()).wrapping_mul(0x0100_0193))
}

/// How deep a folder is, and a number that stands for its path.
fn rank(path: &[Unit]) -> (u32, u32) {
    (path.iter().filter(|&&c| c == SEP as Unit).count().min(255) as u32, hash(0x811c_9dc5, path))
}

fn work(place: &list::Place, shared: &Mutex<Shared>, wake: &Condvar, progress: &Progress) {
    let mut lister = list::Lister::new(place);
    let mut nodes: Vec<Node> = Vec::new();
    let mut names: Vec<u8> = Vec::new();
    let mut subs: Vec<(u32, Vec<Unit>)> = Vec::new();
    let mut ids: Vec<(i64, u32, u32)> = Vec::new();

    let mut lock = shared.lock().unwrap();
    loop {
        let task = loop {
            if progress.cancel.load(Relaxed) {
                wake.notify_all();
                return;
            }
            if let Some(task) = lock.queue.pop() {
                break task;
            }
            if lock.busy == 0 {
                wake.notify_all();
                return;
            }
            lock = wake.wait(lock).unwrap();
        };
        lock.busy += 1;
        drop(lock);

        nodes.clear();
        names.clear();
        subs.clear();
        ids.clear();
        let (mut files, mut bytes) = (0, 0);
        let (depth, here) = rank(&task.path);
        let readable = lister.each(&task.path, |e| {
            if e.dir && !e.enter {
                return; // a link to another folder takes up no space here
            }
            let at = nodes.len() as u32;
            let name = names.len() as u32;
            list::push_name(&mut names, e.name);
            if e.enter {
                let mut path = Vec::with_capacity(task.path.len() + 1 + e.name.len());
                path.extend_from_slice(&task.path);
                path.push(SEP as Unit);
                path.extend_from_slice(e.name);
                subs.push((at, path));
            } else if !e.dir {
                files += 1;
                bytes += e.size;
                if e.size > 0 && e.id != 0 {
                    // The shortest way there comes first, then any fixed order
                    ids.push((e.id, depth << 24 | hash(here, e.name) >> 8, at));
                }
            }
            nodes.push(Node { size: if e.dir { 0 } else { e.size }, name, dir: NONE });
        });
        progress.files.fetch_add(files, Relaxed);
        progress.bytes.fetch_add(bytes, Relaxed);

        lock = shared.lock().unwrap();
        let s = &mut *lock;
        let (first, base) = (s.tree.nodes.len() as u32, s.tree.names.len() as u32);
        if !readable {
            s.tree.unreadable += 1;
        }
        for (at, path) in subs.drain(..) {
            let dir = s.tree.dirs.len() as u32;
            nodes[at as usize].dir = dir;
            s.tree.dirs.push(Dir { node: first + at, first: 0, count: 0, files: 0 });
            s.queue.push(Task { path, dir });
        }
        for n in &mut nodes {
            n.name += base;
        }
        s.ids.extend(ids.iter().map(|&(id, rank, at)| (id, rank, first + at)));
        s.tree.nodes.append(&mut nodes);
        s.tree.names.extend_from_slice(&names);
        let d = &mut s.tree.dirs[task.dir as usize];
        d.first = first;
        d.count = s.tree.nodes.len() as u32 - first;
        s.busy -= 1;
        wake.notify_all();
    }
}

/// Folders holding only things that are rebuilt or downloaded again when needed.
/// Strict on purpose: everything here can be binned with one click.
pub(crate) fn is_rebuildable(tree: &Tree, id: u32, beside: impl Fn(&str) -> bool) -> bool {
    // Every folder comes by here, so the name decides before the path is put together
    let name = tree.name(id);
    let named = |list: &[&str]| list.iter().any(|n| name.eq_ignore_ascii_case(n));
    // Written the Windows way on every system, so there is one list
    let path = || tree.path(id).replace(SEP, "\\").to_ascii_lowercase();
    #[cfg(windows)]
    let known = [r"\appdata\local\npm-cache", r"\appdata\local\pip\cache", r"\appdata\local\nvidia\dxcache", r"\appdata\local\d3dscache", r"\appdata\local\yarn\cache"];
    #[cfg(unix)]
    let known = [r"\.npm\_cacache", r"\.cache\pip", r"\.cache\yarn", r"\.cache\go-build", r"\library\caches\pip", r"\library\caches\yarn", r"\library\caches\go-build", r"\library\caches\homebrew", r"\library\developer\xcode\deriveddata"];
    if known.iter().any(|k| k.rsplit('\\').next().is_some_and(|last| name.eq_ignore_ascii_case(last))) {
        let path = path();
        if known.iter().any(|k| path.ends_with(k)) {
            return true;
        }
    }
    let built = if named(&["node_modules"]) {
        beside("package.json")
    } else {
        named(&["target"]) && beside("cargo.toml") && tree.children(id).any(|c| tree.name(c) == "CACHEDIR.TAG")
    };
    // Installed programs ship folders with these names too, and need them
    #[cfg(windows)]
    let own = ["\\appdata\\", "\\program files", "\\programdata\\", "\\windows\\", "\\."];
    #[cfg(unix)]
    let own = ["\\usr\\", "\\opt\\", "\\nix\\", "\\snap\\", "\\applications\\", ".app\\", "\\library\\", "\\var\\lib\\", "\\."];
    built && {
        let path = path();
        !own.iter().any(|o| path.contains(o))
    }
}
