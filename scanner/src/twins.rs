//! Finds files that are exactly the same.
//!
//! Most files are ruled out by their length and a few small pieces. What is left is
//! compared byte by byte, so there is no chance of two files only looking the same.

use std::collections::HashMap;
use std::fs::{File, Metadata, OpenOptions};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::UNIX_EPOCH;

/// Shared with the UI while files are compared.
#[derive(Default)]
pub struct Search {
    /// Bytes to compare, known once the small pieces have been looked at
    pub todo: AtomicU64,
    pub read: AtomicU64,
    /// Bytes taken up by copies found so far
    pub found: AtomicU64,
    pub cancel: AtomicBool,
}

/// One of several files with the same content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Twin {
    pub id: u32,
    /// When it was last changed, in seconds since 1970
    pub changed: u64,
}

struct Candidate {
    id: u32,
    path: String,
    len: u64,
    changed: u64,
}

const PIECE: usize = 4096;
const CHUNK: usize = 1 << 20;
/// All pieces of one comparison together stay below this
const MEMORY: usize = 32 << 20;

/// Takes groups of files (id and path) that take up the same space. Returns those with the
/// same content, or `None` when cancelled. More than one thread only helps on an SSD.
pub fn twins(groups: Vec<Vec<(u32, String)>>, threads: usize, search: &Search) -> Option<Vec<Vec<Twin>>> {
    let mut alike: Vec<Vec<Candidate>> = each(groups, threads, search, |group| alike(group, search));
    let work = |g: &Vec<Candidate>| g[0].len * g.len() as u64;
    // What frees the most comes first, for those who don't wait until the end
    alike.sort_by_key(|g| std::cmp::Reverse(g[0].len * (g.len() as u64 - 1)));
    search.todo.store(alike.iter().map(work).sum(), Relaxed);
    let found = each(alike, threads, search, |group| same(group, search));
    (!search.cancel.load(Relaxed)).then_some(found)
}

/// Runs `f` for every group on several threads and collects what comes out.
fn each<A: Send, B: Send>(groups: Vec<A>, threads: usize, search: &Search, f: impl Fn(A) -> Vec<B> + Sync) -> Vec<B> {
    let groups: Vec<Mutex<Option<A>>> = groups.into_iter().map(|g| Mutex::new(Some(g))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, groups.len().max(1)) {
            s.spawn(|| {
                while !search.cancel.load(Relaxed)
                    && let Some(group) = groups.get(next.fetch_add(1, Relaxed))
                {
                    let Some(group) = group.lock().unwrap().take() else { continue };
                    let made = f(group);
                    out.lock().unwrap().extend(made);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

fn seconds(about: &Metadata) -> u64 {
    about.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Files that only exist in the cloud would be downloaded by reading them.
fn is_here(about: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Offline, and the two kinds of "fetch when opened"
        about.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) == 0
    }
    #[cfg(not(windows))]
    {
        let _ = about;
        true
    }
}

fn open(path: &str) -> Option<File> {
    let mut how = OpenOptions::new();
    how.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Others may go on using the file, and Windows reads ahead
        how.share_mode(7).custom_flags(0x0800_0000);
    }
    how.open(path).ok()
}

/// Fills the buffer from this place in the file. False when it can't be read or is shorter.
fn read_at(file: &File, mut at: u64, mut b: &mut [u8]) -> bool {
    while !b.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, b, at);
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(file, b, at);
        match n {
            Ok(n) if n > 0 => {
                at += n as u64;
                b = &mut b[n..];
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return false,
        }
    }
    true
}

/// Splits a group by length and by the start, middle and end of each file.
fn alike(group: Vec<(u32, String)>, search: &Search) -> Vec<Vec<Candidate>> {
    let mut lengths: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for (id, path) in group {
        if search.cancel.load(Relaxed) {
            return Vec::new();
        }
        if let Ok(about) = std::fs::symlink_metadata(&path)
            && about.is_file()
            && about.len() > 0
            && is_here(&about)
        {
            lengths.entry(about.len()).or_default().push(Candidate { id, path, len: about.len(), changed: seconds(&about) });
        }
    }
    let mut out = Vec::new();
    let mut piece = [0; PIECE];
    for (len, files) in lengths.into_iter().filter(|g| g.1.len() > 1) {
        let mut pieces: HashMap<u64, Vec<Candidate>> = HashMap::new();
        for c in files {
            if search.cancel.load(Relaxed) {
                return Vec::new();
            }
            let Some(file) = open(&c.path) else { continue };
            let size = PIECE.min(len as usize);
            let last = len - size as u64;
            // Only sorts them into piles, the real comparison comes later
            let mut code = 0u64;
            let readable = [0, last / 2, last].iter().all(|&at| {
                let ok = read_at(&file, at, &mut piece[..size]);
                code = BuildHasherDefault::<DefaultHasher>::default().hash_one((code, &piece[..size]));
                ok
            });
            if readable {
                pieces.entry(code).or_default().push(c);
            }
        }
        out.extend(pieces.into_values().filter(|g| g.len() > 1));
    }
    out
}

/// Compares whole files. Those that differ go on in groups of their own.
fn same(files: Vec<Candidate>, search: &Search) -> Vec<Vec<Twin>> {
    let len = files[0].len;
    // Holding very many files open at once isn't allowed everywhere
    let hold = files.len() <= 32;
    let mut held: Vec<Option<File>> = files.iter().map(|_| None).collect();
    let chunk = (MEMORY / files.len()).clamp(PIECE, CHUNK);
    let mut groups: Vec<Vec<usize>> = vec![(0..files.len()).collect()];
    let mut buffer = vec![0; chunk];
    let mut at = 0;
    while at < len && !groups.is_empty() {
        let size = chunk.min((len - at) as usize);
        let mut next = Vec::new();
        for group in groups {
            // The first file with each content, and all that are like it
            let mut kinds: Vec<(Vec<u8>, Vec<usize>)> = Vec::new();
            let members = group.len() as u64;
            for i in group {
                if search.cancel.load(Relaxed) {
                    return Vec::new();
                }
                let file = held[i].take().or_else(|| open(&files[i].path));
                let read = file.as_ref().is_some_and(|f| read_at(f, at, &mut buffer[..size]));
                if hold {
                    held[i] = file;
                }
                if !read {
                    continue;
                }
                match kinds.iter_mut().find(|k| k.0 == buffer[..size]) {
                    Some(kind) => kind.1.push(i),
                    None => kinds.push((buffer[..size].to_vec(), vec![i])),
                }
            }
            search.read.fetch_add(members * size as u64, Relaxed);
            let before = next.len();
            next.extend(kinds.into_iter().map(|k| k.1).filter(|g| g.len() > 1));
            // Whoever is alone now doesn't have to be read any further
            let left: usize = next[before..].iter().map(Vec::len).sum();
            search.read.fetch_add((members - left as u64) * (len - at - size as u64), Relaxed);
        }
        groups = next;
        at += size as u64;
    }
    let mut out = Vec::new();
    for group in groups {
        // Not those that were written to in the meantime
        let steady = |c: &&Candidate| std::fs::symlink_metadata(&c.path).is_ok_and(|m| m.len() == c.len && seconds(&m) == c.changed);
        let twins: Vec<Twin> = group.iter().map(|&i| &files[i]).filter(steady).map(|c| Twin { id: c.id, changed: c.changed }).collect();
        if twins.len() > 1 {
            search.found.fetch_add(len * (twins.len() as u64 - 1), Relaxed);
            out.push(twins);
        }
    }
    out
}
