//! The fast way on Linux: reads the tables of an ext2, ext3 or ext4 drive straight from
//! the disk instead of asking for every folder. Only reads, and needs the rights to.
//!
//! Sizes are in the inode tables, a few long stretches on the disk. Names are in the
//! blocks of each folder, which are read in the order they have on the disk. The drive is
//! read through the same cache Linux keeps these tables in, so changes that are not on
//! the disk yet are seen too.
//!
//! Whatever is odd (a feature that isn't known here, encrypted names) returns `None`, and
//! the caller scans folder by folder instead. Nothing read from the disk is trusted.

use crate::tree::{Dir, NONE, Node, Tree};
use crate::{Progress, count_once, hash};
use std::collections::HashSet;
use std::fs::File;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

const ROOT: u32 = 2;
/// The most that is read at once
const CHUNK: u64 = 1 << 20;
/// Reading over a small gap is faster than starting again behind it
const GAP: u64 = 32 << 10;

/// What a drive may have that changes how it has to be read. Not here, so not supported:
/// tables spread over the drive (0x10), data beside names (0x1000), files inside inodes (0x8000)
const KNOWN: u32 = 0x2 | 0x4 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x2000 | 0x4000 | 0x10000 | 0x20000;

// How one inode is remembered: how much space it takes in steps of 512 bytes, and:
const SPACE: u64 = (1 << 56) - 1;
const USED: u64 = 1 << 60;
const DIR: u64 = 1 << 61;
/// Has more than one name
const SHARED: u64 = 1 << 62;
/// Already placed in the tree
const SEEN: u64 = 1 << 63;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn read_at(file: &File, at: u64, b: &mut [u8]) -> Option<()> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::read_exact_at(file, b, at).ok();
    // Only so the tests run on Windows too
    #[cfg(windows)]
    return (std::os::windows::fs::FileExt::seek_read(file, b, at).ok()? == b.len()).then_some(());
}

/// A drive is cut in groups, each with its own table of inodes.
struct Group {
    /// Where its table starts, in bytes
    table: u64,
    /// How many of its inodes were ever used, the rest was never written
    used: u32,
    /// Its first inode in our own table
    base: u32,
}

struct Volume {
    file: File,
    block: u64,
    blocks: u64,
    inode: usize,
    per_group: u32,
    groups: Vec<Group>,
    slots: u32,
    /// Sizes may have 48 bits
    huge: bool,
}

/// Blocks of a folder that are next to each other on the disk.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Piece {
    at: u64,
    blocks: u64,
    dir: u32,
}

impl Volume {
    fn open(device: &str) -> Option<Self> {
        let file = File::open(device).ok()?;
        let mut s = [0; 1024];
        read_at(&file, 1024, &mut s)?;
        let (compat, read_only) = (u32_at(&s, 0x60)?, u32_at(&s, 0x64)?);
        let scale = u32_at(&s, 0x18)?;
        if u16_at(&s, 0x38)? != 0xEF53 || scale > 6 || compat & !KNOWN != 0 {
            return None;
        }
        let block = 1024u64 << scale;
        let wide = compat & 0x80 != 0;
        let blocks = u32_at(&s, 4)? as u64 | if wide { (u32_at(&s, 0x150)? as u64) << 32 } else { 0 };
        let inode = if u32_at(&s, 0x4C)? == 0 { 128 } else { u16_at(&s, 0x58)? as usize };
        let each = if wide { u16_at(&s, 0xFE)? as usize } else { 32 };
        let per_group = u32_at(&s, 0x28)?;
        if !inode.is_power_of_two() || !(128..=block as usize).contains(&inode) || !(32..=1024).contains(&each) || (wide && each < 64) || per_group == 0 {
            return None;
        }
        let count = u32_at(&s, 0)?.div_ceil(per_group) as usize;
        let mut list = vec![0; count.checked_mul(each).filter(|&n| n < 1 << 27)?];
        read_at(&file, (u32_at(&s, 0x14)? as u64 + 1) * block, &mut list)?;
        // Only drives with these check marks also say how much of a table is in use
        let trimmed = read_only & 0x410 != 0;
        let mut v = Self { file, block, blocks, inode, per_group, groups: Vec::with_capacity(count), slots: 0, huge: read_only & 8 != 0 };
        for g in list.chunks_exact(each) {
            let high = |at| if wide { u32_at(g, at) } else { Some(0) };
            let table = u32_at(g, 8)? as u64 | (high(0x28)? as u64) << 32;
            let unused = u16_at(g, 0x1C)? as u32 | if wide { (u16_at(g, 0x32)? as u32) << 16 } else { 0 };
            let used = match trimmed {
                true if u16_at(g, 0x12)? & 1 != 0 => 0,
                true => per_group.saturating_sub(unused),
                false => per_group,
            };
            let end = table.checked_mul(block)?.checked_add(used as u64 * inode as u64)?;
            if used > 0 && (table == 0 || end > blocks.checked_mul(block)?) {
                return None;
            }
            v.groups.push(Group { table: table * block, used, base: v.slots });
            v.slots = v.slots.checked_add(used)?;
        }
        // More than half a gigabyte of memory just for sizes is not worth it
        (v.slots < 1 << 26).then_some(v)
    }

    /// Where an inode is in our own table.
    fn slot(&self, inode: u32) -> Option<u32> {
        let i = inode.checked_sub(1)?;
        let g = self.groups.get((i / self.per_group) as usize)?;
        let i = i % self.per_group;
        (i < g.used).then_some(g.base + i)
    }

    fn read(&self, block: u64) -> Option<Vec<u8>> {
        let mut b = vec![0; self.block as usize];
        read_at(&self.file, block.checked_mul(self.block)?, &mut b)?;
        Some(b)
    }

    /// Adds the blocks of a folder. `None` when something about it isn't right.
    fn pieces(&self, r: &[u8], dir: u32, out: &mut Vec<Piece>) -> Option<()> {
        let map = r.get(0x28..0x28 + 60)?;
        if u32_at(r, 0x20)? & 0x80000 != 0 {
            return self.extents(map, None, dir, out);
        }
        // The way of ext2 and ext3: twelve blocks, then blocks full of block numbers
        let mut left = (u32_at(r, 4)? as u64).div_ceil(self.block);
        for i in 0..15 {
            if left > 0 {
                self.pointers(u32_at(map, i * 4)?, i.saturating_sub(11) as u32, &mut left, dir, out)?;
            }
        }
        Some(())
    }

    fn pointers(&self, block: u32, level: u32, left: &mut u64, dir: u32, out: &mut Vec<Piece>) -> Option<()> {
        if level == 0 {
            *left -= 1;
            return if block == 0 { Some(()) } else { self.add(block as u64, 1, dir, out) };
        }
        if block == 0 {
            *left = left.saturating_sub((self.block / 4).checked_pow(level)?);
            return Some(());
        }
        for p in self.read(block as u64)?.chunks_exact(4) {
            if *left == 0 {
                break;
            }
            self.pointers(u32_at(p, 0)?, level - 1, left, dir, out)?;
        }
        Some(())
    }

    /// The way of ext4: a small tree of stretches.
    fn extents(&self, node: &[u8], above: Option<u16>, dir: u32, out: &mut Vec<Piece>) -> Option<()> {
        let (count, depth) = (u16_at(node, 2)? as usize, u16_at(node, 6)?);
        if u16_at(node, 0)? != 0xF30A || above.map_or(depth > 5, |a| depth + 1 != a) {
            return None;
        }
        for e in node.get(12..12 + count * 12)?.chunks_exact(12) {
            if depth > 0 {
                let block = u32_at(e, 4)? as u64 | (u16_at(e, 8)? as u64) << 32;
                self.extents(&self.read(block)?, Some(depth), dir, out)?;
            } else {
                let len = u16_at(e, 4)?;
                // Longer than this means reserved, but not written yet
                if len <= 32768 {
                    self.add(u32_at(e, 8)? as u64 | (u16_at(e, 6)? as u64) << 32, len as u64, dir, out)?;
                }
            }
        }
        Some(())
    }

    fn add(&self, mut at: u64, mut blocks: u64, dir: u32, out: &mut Vec<Piece>) -> Option<()> {
        if at.checked_add(blocks)? > self.blocks {
            return None;
        }
        while blocks > 0 {
            let n = blocks.min((CHUNK / self.block).max(1));
            out.push(Piece { at, blocks: n, dir });
            at += n;
            blocks -= n;
        }
        Some(())
    }

    /// What to remember of one inode, and whether it is a folder. Zero when it is free.
    fn inode(&self, r: &[u8]) -> Option<u64> {
        let (mode, names, flags) = (u16_at(r, 0)?, u16_at(r, 0x1A)?, u32_at(r, 0x20)?);
        if mode == 0 || names == 0 {
            return Some(0);
        }
        if mode & 0xF000 == 0x4000 {
            return Some(USED | DIR);
        }
        let mut space = u32_at(r, 0x1C)? as u64;
        if self.huge {
            space |= (u16_at(r, 0x74)? as u64) << 32;
            if flags & 0x40000 != 0 {
                space = space.checked_mul(self.block / 512)?;
            }
        }
        Some(space.min(SPACE) | USED | if names > 1 { SHARED } else { 0 })
    }
}

/// A name in a folder, both as places in our own table.
struct Name {
    parent: u32,
    slot: u32,
    text: u32,
}

#[derive(Default)]
struct Found {
    texts: Vec<u8>,
    names: Vec<Name>,
}

impl Found {
    /// Reads one block of a folder. The search tree of a big folder is dressed up as
    /// entries without an inode, so it is skipped by itself.
    fn read(&mut self, volume: &Volume, dir: u32, block: &[u8]) {
        let mut at = 0;
        while let (Some(inode), Some(step), Some(&len)) = (u32_at(block, at), u16_at(block, at + 4), block.get(at + 6)) {
            // Only blocks of 64 KB need more than 16 bits
            let step = if step == 0 || step == u16::MAX { block.len() } else { (step & !3) as usize | ((step & 3) as usize) << 16 };
            if step < 8 {
                return;
            }
            if let (Some(name), Some(slot)) = (block.get(at + 8..at + 8 + len as usize), volume.slot(inode))
                && !matches!(name, b"" | b"." | b"..")
            {
                self.names.push(Name { parent: dir, slot, text: self.texts.len() as u32 });
                let text = String::from_utf8_lossy(name);
                self.texts.extend_from_slice(&(text.len() as u16).to_le_bytes());
                self.texts.extend_from_slice(text.as_bytes());
            }
            at += step;
        }
    }
}

/// Runs the same work on several threads, which mostly wait for the disk.
fn together<T: Send>(work: impl Fn() -> Option<T> + Sync) -> Option<Vec<T>> {
    let readers = std::thread::available_parallelism().map_or(4, |n| n.get() * 2).clamp(8, 32);
    std::thread::scope(|s| {
        let all: Vec<_> = (0..readers).map(|_| s.spawn(&work)).collect();
        all.into_iter().map(|t| t.join().ok().flatten()).collect()
    })
}

/// Scans the drive behind `device`, which may also be an image in a file. `closed` are
/// folders, counted from the top of the drive, where another drive is mounted: what is
/// below them on this drive can't be reached.
pub fn scan_volume(device: &str, root: &str, closed: &[String], progress: &Progress) -> Option<Tree> {
    let volume = Volume::open(device)?;

    // First all inodes: (place on the disk, bytes, first slot)
    let mut chunks = Vec::new();
    for g in volume.groups.iter() {
        let bytes = g.used as u64 * volume.inode as u64;
        chunks.extend((0..bytes).step_by(CHUNK as usize).map(|at| (g.table + at, CHUNK.min(bytes - at) as usize, g.base + (at / volume.inode as u64) as u32)));
    }
    let table: Vec<AtomicU64> = (0..volume.slots).map(|_| AtomicU64::new(0)).collect();
    let (next, broken) = (AtomicUsize::new(0), AtomicU32::new(0));
    let parts = together(|| {
        let mut space = vec![0; CHUNK as usize];
        let mut pieces = Vec::new();
        loop {
            let Some(&(at, len, first)) = chunks.get(next.fetch_add(1, Relaxed)).filter(|_| !progress.cancel.load(Relaxed)) else { return Some(pieces) };
            let buffer = &mut space[..len];
            read_at(&volume.file, at, buffer)?;
            let (mut files, mut bytes) = (0, 0);
            for (slot, r) in (first..).zip(buffer.chunks_exact(volume.inode)) {
                let about = volume.inode(r)?;
                if about & DIR != 0 {
                    // The names in it can't be read without its key
                    if u32_at(r, 0x20)? & 0x800 != 0 {
                        return None;
                    }
                    let start = pieces.len();
                    if volume.pieces(r, slot, &mut pieces).is_none() {
                        pieces.truncate(start);
                        broken.fetch_add(1, Relaxed);
                    }
                } else if about != 0 {
                    files += 1;
                    bytes += (about & SPACE) * 512;
                }
                table[slot as usize].store(about, Relaxed);
            }
            progress.files.fetch_add(files, Relaxed);
            progress.bytes.fetch_add(bytes, Relaxed);
        }
    })?;

    // Then the names, in the order of the disk and with neighbours in one go
    let mut pieces = parts.concat();
    pieces.sort_unstable_by_key(|p| p.at);
    let mut reads: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        match reads.last_mut() {
            Some(r) if (p.at + p.blocks - pieces[r.start].at) * volume.block <= CHUNK && (p.at * volume.block).saturating_sub((pieces[i - 1].at + pieces[i - 1].blocks) * volume.block) <= GAP => r.end = i + 1,
            _ => reads.push(i..i + 1),
        }
    }
    next.store(0, Relaxed);
    let found = together(|| {
        let mut space = vec![0; CHUNK as usize];
        let mut found = Found::default();
        loop {
            let Some(read) = reads.get(next.fetch_add(1, Relaxed)).filter(|_| !progress.cancel.load(Relaxed)) else { return Some(found) };
            let part = &pieces[read.clone()];
            let start = part[0].at;
            let end = part.iter().map(|p| p.at + p.blocks).max()?;
            let buffer = space.get_mut(..((end - start) * volume.block) as usize)?;
            read_at(&volume.file, start * volume.block, buffer)?;
            for p in part {
                let from = ((p.at - start) * volume.block) as usize;
                for block in buffer[from..from + (p.blocks * volume.block) as usize].chunks_exact(volume.block as usize) {
                    found.read(&volume, p.dir, block);
                }
            }
        }
    })?;
    if progress.cancel.load(Relaxed) {
        return None;
    }
    drop((pieces, reads));
    let mut tree = build(root, volume.slot(ROOT)?, table, found, closed);
    tree.unreadable = broken.into_inner();
    (!tree.is_empty()).then_some(tree)
}

/// Turns the names into folders with their entries side by side.
fn build(root: &str, top: u32, table: Vec<AtomicU64>, parts: Vec<Found>, closed: &[String]) -> Tree {
    let total: usize = parts.iter().map(|p| p.names.len()).sum();
    let mut tree = Tree::new(root);
    tree.fast = true;
    tree.names.reserve_exact(parts.iter().map(|p| p.texts.len()).sum());
    tree.nodes.reserve_exact(total);

    // Put the names of each folder together: count them, then drop each in its place
    let mut start = vec![0u32; table.len() + 1];
    for n in parts.iter().flat_map(|p| &p.names) {
        start[n.parent as usize + 1] += 1;
    }
    for i in 0..table.len() {
        start[i + 1] += start[i];
    }
    let mut at = start.clone();
    let mut entries = vec![(0u32, 0u32); total];
    for p in parts {
        let base = tree.names.len() as u32;
        tree.names.extend_from_slice(&p.texts);
        for n in p.names {
            let place = &mut at[n.parent as usize];
            entries[*place as usize] = (n.slot, n.text + base);
            *place += 1;
        }
    }
    drop(at);
    let inside = |slot: u32| &entries[start[slot as usize] as usize..start[slot as usize + 1] as usize];
    let text = |names: &[u8], at: u32| {
        let at = at as usize;
        at + 2..at + 2 + u16::from_le_bytes([names[at], names[at + 1]]) as usize
    };

    // Folders with another drive on top are shown, but not what is below
    let shut: HashSet<u32> = closed
        .iter()
        .filter_map(|path| path.split('/').filter(|p| !p.is_empty()).try_fold(top, |at, part| inside(at).iter().find(|e| &tree.names[text(&tree.names, e.1)] == part.as_bytes()).map(|e| e.0)))
        .collect();

    // The same order as folder by folder, so both count a shared file in the same place
    let here = root.trim_end_matches('/');
    let mut ids = Vec::new();
    let mut stack = vec![(top, 0u32, here.matches('/').count() as u32, hash(0x811c_9dc5, here.as_bytes()))];
    table[top as usize].fetch_or(SEEN, Relaxed);
    while let Some((slot, dir, depth, path)) = stack.pop() {
        let first = tree.nodes.len() as u32;
        for &(slot, name) in inside(slot) {
            let about = table[slot as usize].load(Relaxed);
            let node = tree.nodes.len() as u32;
            if about & DIR != 0 {
                if about & SEEN != 0 {
                    continue;
                }
                table[slot as usize].store(about | SEEN, Relaxed);
                let sub = tree.dirs.len() as u32;
                tree.dirs.push(Dir { node, first: 0, count: 0, files: 0 });
                tree.nodes.push(Node { size: 0, name, dir: sub });
                if !shut.contains(&slot) {
                    stack.push((slot, sub, depth + 1, hash(hash(path, b"/"), &tree.names[text(&tree.names, name)])));
                }
            } else if about != 0 {
                let size = (about & SPACE) * 512;
                if about & SHARED != 0 && size > 0 {
                    ids.push((slot as i64, depth.min(255) << 24 | hash(path, &tree.names[text(&tree.names, name)]) >> 8, node));
                }
                tree.nodes.push(Node { size, name, dir: NONE });
            }
        }
        let d = &mut tree.dirs[dir as usize];
        d.first = first;
        d.count = tree.nodes.len() as u32 - first;
    }
    count_once(&mut tree, ids);
    tree.finish();
    tree
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use super::*;
    use crate::list::{Mount, mounts};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::path::Path;

    /// The mount of a whole ext2, ext3 or ext4 drive that `root` is the top of.
    fn mount_of(root: &str, all: &[Mount]) -> Option<usize> {
        let real = std::fs::canonicalize(root).ok()?;
        all.iter().position(|m| Path::new(&m.point) == real && m.is_whole() && ["ext2", "ext3", "ext4"].contains(&m.kind.as_str()))
    }

    /// Whether the fast way could work here, with enough rights.
    pub fn is_fast(root: &str) -> bool {
        mount_of(root, &mounts()).is_some()
    }

    /// Scans a whole drive. `None` when that isn't possible or was cancelled.
    pub fn scan(root: &str, progress: &Progress) -> Option<Tree> {
        let all = mounts();
        let mount = &all[mount_of(root, &all)?];
        let folder = File::open(&mount.point).ok()?;
        let number = folder.metadata().ok()?.dev();
        // The name in the list can be old or made up, like /dev/root. The number is right
        let (major, minor) = ((number >> 8 & 0xFFF) | (number >> 32 & !0xFFF), (number & 0xFF) | (number >> 12 & !0xFF));
        let device = [mount.source.clone(), format!("/dev/block/{major}:{minor}")]
            .into_iter()
            .find(|d| std::fs::metadata(d).is_ok_and(|m| m.file_type().is_block_device() && m.rdev() == number))?;
        // No use in waiting for the disk when we may not read it
        File::open(&device).ok()?;
        settle(folder);
        let closed: Vec<String> = all
            .iter()
            .filter_map(|m| {
                let below = Path::new(&m.point).strip_prefix(&mount.point).ok()?;
                // A folder can also be mounted on itself, then it is still this drive
                let itself = m.source == mount.source && Path::new(&m.inner).strip_prefix("/") == Ok(below);
                below.to_str().filter(|p| !p.is_empty() && !itself).map(Into::into)
            })
            .collect();
        scan_volume(&device, &mount.point, &closed, progress)
    }

    /// Files that were just written have no place on the disk yet, so they would seem
    /// empty. Gives Linux a moment to write them, but doesn't wait for a long copy.
    fn settle(folder: File) {
        unsafe extern "C" {
            fn syncfs(fd: i32) -> i32;
        }
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: the file stays open until the call is over.
            unsafe { syncfs(folder.as_raw_fd()) };
            let _ = tell.send(());
        });
        let _ = told.recv_timeout(std::time::Duration::from_millis(1500));
    }
}
#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::{is_fast, scan};

#[cfg(test)]
mod tests {
    use super::*;

    /// A small drive with blocks of 4096 bytes and one group of 32 inodes.
    struct Image {
        bytes: Vec<u8>,
        next: usize,
    }

    impl Image {
        fn new() -> Self {
            let mut i = Self { bytes: vec![0; 40 * 4096], next: 10 };
            for (at, v) in [(0, 32u32), (4, 40), (0x18, 2), (0x28, 32), (0x4C, 1), (0x60, 0x2C6), (0x64, 0x408)] {
                i.put(1024 + at, &v.to_le_bytes());
            }
            i.put(1024 + 0x38, &0xEF53u16.to_le_bytes());
            i.put(1024 + 0x58, &256u16.to_le_bytes());
            i.put(1024 + 0xFE, &64u16.to_le_bytes());
            i.put(4096 + 8, &3u32.to_le_bytes());
            // The last two inodes were never used
            i.put(4096 + 0x1C, &2u16.to_le_bytes());
            i
        }
        fn put(&mut self, at: usize, b: &[u8]) {
            self.bytes[at..at + b.len()].copy_from_slice(b);
        }
        fn inode(&mut self, id: usize, mode: u16, names: u16, sectors: u32) -> usize {
            let at = 3 * 4096 + (id - 1) * 256;
            self.put(at, &mode.to_le_bytes());
            self.put(at + 0x1A, &names.to_le_bytes());
            self.put(at + 0x1C, &sectors.to_le_bytes());
            at
        }
        fn entries(&mut self, list: &[(u32, &str)]) -> usize {
            let (block, mut at) = (self.next, self.next * 4096);
            self.next += 1;
            for (i, (id, name)) in list.iter().enumerate() {
                let step = if i + 1 == list.len() { (block + 1) * 4096 - at } else { (8 + name.len()).next_multiple_of(4) };
                self.put(at, &id.to_le_bytes());
                self.put(at + 4, &(step as u16).to_le_bytes());
                self.put(at + 6, &[name.len() as u8]);
                self.put(at + 8, name.as_bytes());
                at += step;
            }
            block
        }
        fn folder(&mut self, id: usize, list: &[(u32, &str)]) {
            let (block, at) = (self.entries(list) as u32, self.inode(id, 0x41ED, 2, 8));
            self.put(at + 4, &4096u32.to_le_bytes());
            self.put(at + 0x20, &0x80000u32.to_le_bytes());
            self.put(at + 0x28, &[0x0A, 0xF3, 1, 0, 4, 0, 0, 0]);
            self.put(at + 0x28 + 12 + 4, &1u16.to_le_bytes());
            self.put(at + 0x28 + 12 + 8, &block.to_le_bytes());
        }
        fn scan(&self, closed: &[String]) -> Option<Tree> {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!("blackdisk-ext4-{}-{}.img", std::process::id(), NEXT.fetch_add(1, Relaxed)));
            std::fs::write(&path, &self.bytes).unwrap();
            let tree = scan_volume(path.to_str().unwrap(), "/", closed, &Progress::default());
            std::fs::remove_file(&path).unwrap();
            tree
        }
    }

    fn sample() -> Image {
        let mut i = Image::new();
        i.folder(2, &[(2, "."), (2, ".."), (12, "games"), (14, "b.txt"), (15, "mnt"), (0, "deleted"), (20, "gone.txt"), (31, "never")]);
        i.folder(12, &[(12, "."), (2, ".."), (13, "save é.dat"), (14, "same.txt"), (17, "old")]);
        i.inode(13, 0x81A4, 1, 24);
        i.inode(14, 0x81A4, 2, 8);
        i.folder(15, &[(15, "."), (2, ".."), (16, "hidden.bin")]);
        i.inode(16, 0x81A4, 1, 800);
        // A folder in the way of ext2, whose second block is found through another one
        let (first, last) = (i.entries(&[(17, "."), (2, "..")]) as u32, i.entries(&[(18, "far.bin")]) as u32);
        let at = i.inode(17, 0x41ED, 2, 112);
        i.put(at + 4, &(13 * 4096u32).to_le_bytes());
        i.put(at + 0x28, &first.to_le_bytes());
        i.put(at + 0x28 + 48, &(i.next as u32).to_le_bytes());
        i.put(i.next * 4096, &last.to_le_bytes());
        // Very large, counted in blocks
        let at = i.inode(18, 0x81A4, 1, 5);
        i.put(at + 0x20, &0x40000u32.to_le_bytes());
        i
    }

    #[test]
    fn a_whole_drive_is_read() {
        let tree = sample().scan(&["mnt".into(), "not/there".into()]).unwrap();
        let mut all: Vec<_> = (1..tree.len() as u32).map(|id| (tree.path(id).replace("/\\", "/").replace('\\', "/"), tree.size(id), tree.files(id))).collect();
        all.sort();
        let want = [
            ("/b.txt", 4096, 1),
            ("/games", 12288 + 20480, 3),
            ("/games/old", 20480, 1),
            ("/games/old/far.bin", 20480, 1),
            ("/games/same.txt", 0, 1), // counted once, on the shortest way there
            ("/games/save é.dat", 12288, 1),
            ("/mnt", 0, 0),
        ];
        assert_eq!(all, want.map(|(p, s, f)| (p.to_string(), s, f)));
        assert_eq!((tree.size(0), tree.files(0), tree.unreadable), (4096 + 12288 + 20480, 4, 0));
        assert_eq!(sample().scan(&[]).unwrap().files(0), 5, "nothing on top of it");
    }

    #[test]
    fn odd_drives_are_left_to_the_other_way() {
        for (at, value) in [(1024 + 0x38, 0), (1024 + 0x61, 0x90), (1024 + 0x18, 9), (1024 + 0x58, 3)] {
            let mut i = sample();
            i.bytes[at] = value;
            assert!(i.scan(&[]).is_none(), "{at:x}");
        }
        // An encrypted folder
        let mut i = sample();
        i.bytes[3 * 4096 + 11 * 256 + 0x21] |= 8;
        assert!(i.scan(&[]).is_none());
        // A folder that points outside the drive is counted, the rest is still there
        let mut i = sample();
        i.bytes[3 * 4096 + 11 * 256 + 0x28 + 12 + 10] = 9;
        assert!(i.scan(&[]).is_some_and(|t| t.unreadable == 1 && t.files(0) == 2));
    }

    #[test]
    fn nonsense_never_panics() {
        let good = sample();
        let mut seed = 1u32;
        for _ in 0..400 {
            let mut i = Image { bytes: good.bytes.clone(), next: 0 };
            for _ in 0..12 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                // Mostly where there is something: the head, the table and the folders
                let at = [1024, 4096, 3 * 4096 + 256, 3 * 4096 + 11 * 256, 10 * 4096, 14 * 4096][seed as usize % 6];
                i.bytes[at + (seed >> 8) as usize % 1024 % if at == 4096 { 64 } else { 1024 }] = (seed >> 24) as u8;
            }
            i.scan(&["mnt".into()]);
        }
    }
}
