//! The fast way: reads the file index of an NTFS drive (the MFT) straight from the
//! disk instead of asking for every folder. Only reads, and needs administrator rights.
//!
//! Whatever is odd (another file system, a damaged record) returns `None`, and the
//! caller scans folder by folder instead. Nothing read from the disk is trusted:
//! every offset is checked, because a panic would close the app.

use crate::tree::{Dir, NONE, Node, Tree, push_name};
use crate::{NAME_SURROGATE, Progress};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GetLastError};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED, ReadFile};
use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::CreateEventW;

/// Record of the root folder; everything below 24 belongs to NTFS itself.
const ROOT: u32 = 5;
const FIRST_FILE: u32 = 24;
const CHUNK: u64 = 1 << 20;

const DIR: u8 = 1;
const LINK: u8 = 2;
/// Already placed in the tree
const SEEN: u8 = 4;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// A piece of a file on the disk, in clusters. `at` is `None` for a hole.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Run {
    at: Option<u64>,
    len: u64,
}

struct Volume {
    file: File,
    cluster: u64,
    record: usize,
}

/// One attribute of a record: its kind and all its bytes.
struct Attr<'a> {
    kind: u32,
    raw: &'a [u8],
}

impl<'a> Attr<'a> {
    fn resident(&self) -> bool {
        self.raw.get(8) == Some(&0)
    }
    fn unnamed(&self) -> bool {
        self.raw.get(9) == Some(&0)
    }
    fn value(&self) -> Option<&'a [u8]> {
        let (len, at) = (u32_at(self.raw, 0x10)? as usize, u16_at(self.raw, 0x14)? as usize);
        self.raw.get(at..at.checked_add(len)?)
    }
    /// Space on the disk. `None` when this is only a later part of a long list of pieces.
    fn space(&self) -> Option<u64> {
        if self.resident() {
            // Tiny files live inside the index; Windows counts them in steps of 8 bytes
            return Some((u32_at(self.raw, 0x10)? as u64).next_multiple_of(8));
        }
        if u64_at(self.raw, 0x10)? != 0 {
            return None;
        }
        // Compressed and sparse files take less than their full length
        let squeezed = u16_at(self.raw, 0x0C)? & 0x80FF != 0;
        u64_at(self.raw, if squeezed { 0x40 } else { 0x28 })
    }
    fn runs(&self) -> Option<Vec<Run>> {
        decode_runs(self.raw.get(u16_at(self.raw, 0x20)? as usize..)?)
    }
}

fn decode_runs(b: &[u8]) -> Option<Vec<Run>> {
    let (mut runs, mut i, mut lcn) = (Vec::new(), 0, 0i64);
    loop {
        let head = *b.get(i)?;
        if head == 0 {
            return Some(runs);
        }
        let (n, m) = ((head & 15) as usize, (head >> 4) as usize);
        if n == 0 || n > 8 || m > 8 {
            return None;
        }
        let len = b.get(i + 1..i + 1 + n)?.iter().rev().fold(0u64, |v, &x| v << 8 | x as u64);
        let step = b.get(i + 1 + n..i + 1 + n + m)?;
        let at = if m == 0 {
            None
        } else {
            // Signed, counted from the previous piece
            let start = if step[m - 1] & 0x80 != 0 { -1i64 } else { 0 };
            lcn = lcn.checked_add(step.iter().rev().fold(start, |v, &x| v << 8 | x as i64))?;
            Some(u64::try_from(lcn).ok()?)
        };
        runs.push(Run { at, len });
        i += 1 + n + m;
    }
}

/// Undoes the check marks NTFS puts at the end of every 512 bytes. False for a
/// free, unfinished or damaged record.
fn repair(r: &mut [u8]) -> bool {
    let mut fix = || {
        if r.get(..4)? != b"FILE" {
            return None;
        }
        let (at, count) = (u16_at(r, 4)? as usize, u16_at(r, 6)? as usize);
        let mark = u16_at(r, at)?;
        for i in 1..count {
            let end = i * 512 - 2;
            if u16_at(r, end)? != mark {
                return None;
            }
            let real = u16_at(r, at + i * 2)?.to_le_bytes();
            r.get_mut(end..end + 2)?.copy_from_slice(&real);
        }
        Some(())
    };
    fix().is_some()
}

fn attrs(r: &[u8]) -> impl Iterator<Item = Attr<'_>> {
    let mut at = u16_at(r, 0x14).unwrap_or(u16::MAX) as usize;
    std::iter::from_fn(move || {
        let kind = u32_at(r, at)?;
        let len = u32_at(r, at.checked_add(4)?)? as usize;
        if kind == u32::MAX || len < 24 {
            return None;
        }
        let raw = r.get(at..at.checked_add(len)?)?;
        at += len;
        Some(Attr { kind, raw })
    })
}

/// Memory that starts where the disk wants it, for reads that skip the Windows cache.
#[repr(align(4096))]
#[derive(Clone, Copy)]
struct Page(#[allow(dead_code, reason = "only read as plain bytes")] [u8; 4096]);

struct Buffer {
    pages: Vec<Page>,
    len: usize,
}

impl Buffer {
    fn new(len: usize) -> Self {
        Self { pages: vec![Page([0; 4096]); len.div_ceil(4096)], len }
    }
}

impl std::ops::Deref for Buffer {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the pages are nothing but bytes, back to back, and hold at least `len`.
        unsafe { std::slice::from_raw_parts(self.pages.as_ptr().cast(), self.len) }
    }
}

impl std::ops::DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above.
        unsafe { std::slice::from_raw_parts_mut(self.pages.as_mut_ptr().cast(), self.len) }
    }
}
impl Volume {
    fn open(name: &str) -> Option<Self> {
        // One handle for all readers: with the first read on a handle Windows writes
        // everything that is waiting to the disk, so 16 handles would wait 16 times
        let file = OpenOptions::new().read(true).share_mode(7).custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED).open(name).ok()?;
        let mut v = Self { file, cluster: 0, record: 0 };
        let boot = v.read(0, 4096)?;
        if boot.get(3..11)? != b"NTFS    " {
            return None;
        }
        let shift = |b: u8, unit: u64| if b < 0x80 { Some(b as u64 * unit) } else { 1u64.checked_shl(256 - b as u32) };
        v.cluster = shift(boot[0x0D], 1)?.checked_mul(u16_at(&boot, 0x0B)? as u64)?;
        v.record = shift(boot[0x40], v.cluster)? as usize;
        // Reads have to start and end on 4096 bytes; smaller clusters are too rare to support
        let sane = v.cluster.is_power_of_two() && v.cluster >= 4096 && v.record.is_power_of_two() && (1024..=65536).contains(&v.record) && v.cluster >= v.record as u64;
        sane.then_some(v)
    }

    fn read(&self, at: u64, len: usize) -> Option<Buffer> {
        let mut b = Buffer::new(len);
        self.fill(at, &mut b)?;
        Some(b)
    }

    /// Several threads may read at the same time.
    fn fill(&self, mut at: u64, mut b: &mut [u8]) -> Option<()> {
        let handle = self.file.as_raw_handle();
        // SAFETY: a plain event, closed below.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return None;
        }
        while !b.is_empty() {
            let mut state = OVERLAPPED { hEvent: event, ..Default::default() };
            state.Anonymous.Anonymous.Offset = at as u32;
            state.Anonymous.Anonymous.OffsetHigh = (at >> 32) as u32;
            let mut n = 0;
            // SAFETY: once a read has started this waits until it is over, so the
            // buffer and `state` are never let go while Windows still uses them.
            let ok = unsafe {
                let started = ReadFile(handle, b.as_mut_ptr(), b.len().min(1 << 30) as u32, std::ptr::null_mut(), &mut state) != 0 || GetLastError() == ERROR_IO_PENDING;
                started && GetOverlappedResult(handle, &state, &mut n, 1) != 0
            };
            if !ok || n == 0 {
                break;
            }
            at += n as u64;
            b = &mut b[n as usize..];
        }
        // SAFETY: opened above and not used again.
        unsafe { CloseHandle(event) };
        b.is_empty().then_some(())
    }
    /// Reads one record through the pieces known so far.
    fn record(&self, runs: &[Run], id: u64) -> Option<Vec<u8>> {
        let mut at = id.checked_mul(self.record as u64)?;
        for run in runs {
            let bytes = run.len.checked_mul(self.cluster)?;
            if at < bytes {
                // Whole clusters only, that is what a raw drive allows
                let start = at / self.cluster * self.cluster;
                let block = self.read(run.at?.checked_mul(self.cluster)? + start, self.cluster as usize)?;
                let from = (at - start) as usize;
                let mut r = block.get(from..from + self.record)?.to_vec();
                return repair(&mut r).then_some(r);
            }
            at -= bytes;
        }
        None
    }

    /// All bytes of an attribute, wherever they are.
    fn load(&self, a: &Attr) -> Option<Vec<u8>> {
        if a.resident() {
            return Some(a.value()?.to_vec());
        }
        let mut bytes = Vec::new();
        for run in a.runs()? {
            let len = usize::try_from(run.len.checked_mul(self.cluster)?).ok().filter(|&n| n < 1 << 26)?;
            bytes.extend_from_slice(&self.read(run.at?.checked_mul(self.cluster)?, len)?);
        }
        bytes.truncate(u64_at(a.raw, 0x30)? as usize);
        Some(bytes)
    }

    /// Where the index itself is on the disk, how many records it has and which
    /// of them are in use (one bit each, empty when unknown).
    fn index(&self) -> Option<(Vec<Run>, u64, Vec<u8>)> {
        let boot = self.read(0, 4096)?;
        let start = [Run { at: Some(u64_at(&boot, 0x30)?), len: 1 }];
        let first = self.record(&start, 0)?;
        let data = attrs(&first).find(|a| a.kind == 0x80 && a.unnamed() && !a.resident())?;
        let used = u64_at(data.raw, 0x38)?;
        let mut runs = data.runs()?;
        // An index in very many pieces lists the rest of them in other records
        if let Some(list) = attrs(&first).find(|a| a.kind == 0x20) {
            let bytes = self.load(&list)?;
            let (mut at, mut last) = (0, 0);
            while let (Some(kind), Some(len)) = (u32_at(&bytes, at), u16_at(&bytes, at + 4)) {
                if len < 26 {
                    break;
                }
                let id = u64_at(&bytes, at + 0x10)? & 0xFFFF_FFFF_FFFF;
                if kind == 0x80 && id != 0 && id != last {
                    last = id;
                    for a in attrs(&self.record(&runs, id)?).filter(|a| a.kind == 0x80 && a.unnamed()) {
                        runs.extend(a.runs()?);
                    }
                }
                at += len as usize;
            }
        }
        let held = runs.iter().try_fold(0u64, |sum, r| sum.checked_add(r.len.checked_mul(self.cluster)?))?;
        let in_use = attrs(&first).find(|a| a.kind == 0xB0).and_then(|a| self.load(&a)).unwrap_or_default();
        (held >= used).then_some((runs, used / self.record as u64, in_use))
    }
}

/// A name in a folder. A file with several hard links has several of them.
struct Name {
    parent: u32,
    record: u32,
    text: u32,
}

/// Sizes and kinds by record number, filled in by all readers at once.
struct Table {
    sizes: Vec<AtomicU64>,
    flags: Vec<AtomicU8>,
}

impl Table {
    fn new(count: usize) -> Self {
        Self { sizes: (0..count).map(|_| AtomicU64::new(0)).collect(), flags: (0..count).map(|_| AtomicU8::new(0)).collect() }
    }
}

/// The names in one piece of the index.
#[derive(Default)]
struct Found {
    texts: Vec<u8>,
    names: Vec<Name>,
    files: u64,
    bytes: u64,
}

impl Found {
    fn read(&mut self, id: u32, r: &mut [u8], table: &Table) -> Option<()> {
        // Free records are skipped before anything else is looked at
        if u16_at(r, 0x16)? & 1 == 0 || !repair(r) {
            return None;
        }
        // A crowded record continues in others, which point back to it
        let base = u64_at(r, 0x20)? & 0xFFFF_FFFF_FFFF;
        let own = base == 0;
        let id = if own { id } else { u32::try_from(base).ok()? };
        let (size_of, flags_of) = (table.sizes.get(id as usize)?, table.flags.get(id as usize)?);
        let mut flags = if own && u16_at(r, 0x16)? & 2 != 0 { DIR } else { 0 };
        for a in attrs(r) {
            match a.kind {
                0x30 => {
                    let Some(v) = a.value() else { continue };
                    let (Some(parent), Some(&len), Some(&space)) = (u64_at(v, 0), v.get(0x40), v.get(0x41)) else { continue };
                    let Some(text) = v.get(0x42..0x42 + len as usize * 2) else { continue };
                    if space == 2 {
                        continue; // the short DOS name of something that has a real one
                    }
                    let Ok(parent) = u32::try_from(parent & 0xFFFF_FFFF_FFFF) else { continue };
                    if parent as usize >= table.sizes.len() {
                        continue;
                    }
                    self.names.push(Name { parent, record: id, text: self.texts.len() as u32 });
                    push_name(&mut self.texts, text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
                }
                0x80 if a.unnamed() => {
                    if let Some(size) = a.space() {
                        size_of.store(size, Relaxed);
                        self.bytes += size;
                    }
                }
                0xC0 if a.resident() && a.value().and_then(|v| u32_at(v, 0)).is_some_and(|tag| tag & NAME_SURROGATE != 0) => flags |= LINK,
                _ => {}
            }
        }
        self.files += (own && flags & DIR == 0 && id >= FIRST_FILE) as u64;
        if flags != 0 {
            flags_of.fetch_or(flags, Relaxed);
        }
        Some(())
    }
}

/// Scans a whole drive such as `C:\`. `None` when that isn't possible or was cancelled.
pub fn scan(root: &str, progress: &Progress) -> Option<Tree> {
    match root.trim_end_matches('\\').as_bytes() {
        [l, b':'] if l.is_ascii_alphabetic() => scan_volume(&format!(r"\\.\{}:", *l as char), root, progress),
        _ => None,
    }
}

/// Scans the NTFS volume behind `device`, which may also be an image in a file.
pub fn scan_volume(device: &str, root: &str, progress: &Progress) -> Option<Tree> {
    let volume = Volume::open(device)?;
    let (runs, count, in_use) = volume.index()?;
    let count = u32::try_from(count).ok()?;

    // (place on the disk, bytes, first record)
    let mut chunks = Vec::new();
    let mut first = 0u64;
    for run in &runs {
        let (start, bytes) = (run.at?.checked_mul(volume.cluster)?, run.len.checked_mul(volume.cluster)?);
        for at in (0..bytes).step_by(CHUNK.max(volume.cluster) as usize) {
            let len = CHUNK.max(volume.cluster).min(bytes - at);
            let records = len / volume.record as u64;
            // Stretches where everything was deleted need no reading
            let empty = in_use.get(first as usize / 8..((first + records) as usize).div_ceil(8)).is_some_and(|b| b.iter().all(|&b| b == 0));
            if first < count as u64 && !empty {
                chunks.push((start + at, len as usize, first as u32));
            }
            first += records;
        }
    }

    let table = Table::new(count as usize);
    let next = AtomicUsize::new(0);
    let readers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16);
    let parts: Option<Vec<Vec<(usize, Found)>>> = std::thread::scope(|s| {
        let work = || {
            let mut space = Buffer::new(CHUNK.max(volume.cluster) as usize);
            let mut all = Vec::new();
            loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(&(at, len, first)) = chunks.get(i).filter(|_| !progress.cancel.load(Relaxed)) else { return Some(all) };
                let buffer = &mut space[..len];
                volume.fill(at, buffer)?;
                let records = len / volume.record;
                let mut found = Found { names: Vec::with_capacity(records), texts: Vec::with_capacity(records * 32), ..Default::default() };
                for (id, r) in (first..count).zip(buffer.chunks_exact_mut(volume.record)) {
                    found.read(id, r, &table);
                }
                progress.files.fetch_add(found.files, Relaxed);
                progress.bytes.fetch_add(found.bytes, Relaxed);
                all.push((i, found));
            }
        };
        let all: Vec<_> = (0..readers).map(|_| s.spawn(work)).collect();
        all.into_iter().map(|t| t.join().ok().flatten()).collect()
    });
    let mut parts: Vec<_> = parts?.into_iter().flatten().collect();
    if progress.cancel.load(Relaxed) {
        return None;
    }
    // Back in the order of the index, so every scan gives the same tree
    parts.sort_unstable_by_key(|p| p.0);
    let tree = build(root, table, parts.into_iter().map(|p| p.1).collect());
    (!tree.is_empty()).then_some(tree)
}

/// Turns the names into folders with their entries side by side.
fn build(root: &str, table: Table, parts: Vec<Found>) -> Tree {
    let count = table.sizes.len();
    let total: usize = parts.iter().map(|p| p.names.len()).sum();
    let mut tree = Tree::new(root);
    tree.fast = true;
    tree.names.reserve_exact(parts.iter().map(|p| p.texts.len()).sum());
    tree.nodes.reserve_exact(total);

    // Put the names of each folder together: count them, then drop each in its place
    let mut start = vec![0u32; count + 1];
    for n in parts.iter().flat_map(|p| &p.names) {
        start[n.parent as usize + 1] += 1;
    }
    for i in 0..count {
        start[i + 1] += start[i];
    }
    let mut at = start.clone();
    let mut entries = vec![(0u32, 0u32); total];
    for p in parts {
        let base = tree.names.len() as u32;
        tree.names.extend_from_slice(&p.texts);
        for n in p.names {
            let place = &mut at[n.parent as usize];
            entries[*place as usize] = (n.record, n.text + base);
            *place += 1;
        }
    }
    drop(at);

    let mut stack = vec![(ROOT, 0u32)];
    while let Some((record, dir)) = stack.pop() {
        let first = tree.nodes.len() as u32;
        let Some(&end) = start.get(record as usize + 1) else { continue };
        for &(record, text) in entries[start[record as usize] as usize..end as usize].iter().filter(|e| e.0 >= FIRST_FILE) {
            let f = table.flags[record as usize].fetch_or(SEEN, Relaxed);
            let again = f & SEEN != 0;
            if f & DIR == 0 {
                // A file with several names takes up space once
                tree.nodes.push(Node { size: if again { 0 } else { table.sizes[record as usize].load(Relaxed) }, name: text, dir: NONE });
            } else if f & LINK == 0 && !again {
                let sub = tree.dirs.len() as u32;
                tree.dirs.push(Dir { node: tree.nodes.len() as u32, first: 0, count: 0, files: 0 });
                tree.nodes.push(Node { size: 0, name: text, dir: sub });
                stack.push((record, sub));
            }
        }
        let d = &mut tree.dirs[dir as usize];
        d.first = first;
        d.count = tree.nodes.len() as u32 - first;
    }
    tree.finish();
    tree
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_decoded() {
        // 0x18 clusters at 0x5634, then 0x10 clusters 0x20 before that, then a hole of 4
        let raw = [0x21, 0x18, 0x34, 0x56, 0x11, 0x10, 0xE0, 0x01, 0x04, 0x00];
        assert_eq!(decode_runs(&raw).unwrap(), [Run { at: Some(0x5634), len: 0x18 }, Run { at: Some(0x5614), len: 0x10 }, Run { at: None, len: 4 }]);
        assert!(decode_runs(&[0x21, 0x18]).is_none(), "cut off");
        assert!(decode_runs(&[0x11, 1, 0x80, 0]).is_none(), "before the start of the disk");
    }

    fn attr(kind: u32, value: &[u8]) -> Vec<u8> {
        let len = (24 + value.len()).next_multiple_of(8);
        let mut a = vec![0; len];
        a[..4].copy_from_slice(&kind.to_le_bytes());
        a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        a[0x10..0x14].copy_from_slice(&(value.len() as u32).to_le_bytes());
        a[0x14] = 24;
        a[24..24 + value.len()].copy_from_slice(value);
        a
    }
    fn named(parent: u64, name: &str, space: u8) -> Vec<u8> {
        let mut v = vec![0; 0x42];
        v[..8].copy_from_slice(&(parent | 7 << 48).to_le_bytes());
        v[0x40] = name.encode_utf16().count() as u8;
        v[0x41] = space;
        v.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        attr(0x30, &v)
    }
    fn record(state: u16, base: u64, list: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vec![0; 1024];
        r[..4].copy_from_slice(b"FILE");
        r[4] = 0x30;
        r[6] = 3;
        r[0x14] = 0x38;
        r[0x16..0x18].copy_from_slice(&state.to_le_bytes());
        r[0x20..0x28].copy_from_slice(&base.to_le_bytes());
        let mut at = 0x38;
        for a in list {
            r[at..at + a.len()].copy_from_slice(a);
            at += a.len();
        }
        r[at..at + 4].fill(0xFF);
        // The check marks: the real bytes move to the front of the record
        r[0x30..0x32].copy_from_slice(&[0xAB, 0xCD]);
        for i in 1..3 {
            let end = i * 512 - 2;
            let real = [r[end], r[end + 1]];
            r[0x30 + i * 2..0x32 + i * 2].copy_from_slice(&real);
            r[end..end + 2].copy_from_slice(&[0xAB, 0xCD]);
        }
        r
    }

    #[test]
    fn records_become_a_tree() {
        let table = Table::new(40);
        let mut found = Found::default();
        let mut read = |id: u32, mut r: Vec<u8>| found.read(id, &mut r, &table).is_some();
        assert!(read(30, record(3, 0, &[named(5, "Games", 3)])));
        // Two names for one file, one of them in a record that continues it, plus a DOS name
        assert!(read(31, record(1, 0, &[named(30, "save é.dat", 1), named(30, "SAVE~1.DAT", 2), attr(0x80, &[1; 100])])));
        assert!(read(32, record(1, 31, &[named(5, "copy.dat", 1)])));
        // A junction is left out, a deleted file too
        assert!(read(33, record(3, 0, &[named(5, "Junction", 3), attr(0xC0, &0xA000_0003u32.to_le_bytes())])));
        assert!(!read(34, record(0, 0, &[named(5, "gone.txt", 3), attr(0x80, &[1; 50])])));
        let mut torn = record(1, 0, &[named(5, "torn.txt", 3)]);
        torn[1022] = 0;
        assert!(!read(35, torn));

        let tree = build(r"C:\", table, vec![found]);
        let mut paths: Vec<_> = (1..tree.len() as u32).map(|id| (tree.path(id), tree.files(id))).collect();
        paths.sort();
        assert_eq!(paths, [(r"C:\Games".into(), 1), (r"C:\Games\save é.dat".into(), 1), (r"C:\copy.dat".into(), 1)]);
        assert_eq!((tree.size(0), tree.files(0)), (104, 2), "counted once");
    }

    /// Or a shared file would seem to shrink in one folder and grow in another.
    #[test]
    fn shared_files_stay_where_they_were_counted() {
        let scan = |extra: &[(u32, Vec<u8>)]| {
            let table = Table::new(200);
            let mut all: Vec<(u32, Vec<u8>)> = extra.to_vec();
            for (id, name) in [(40, "Windows"), (60, "WinSxS"), (80, "Other")] {
                all.push((id, record(3, 0, &[named(5, name, 3)])));
            }
            for id in 100..130 {
                let name = format!("{id}.dll");
                let homes = [[40, 60], [60, 80], [80, 40]][id as usize % 3];
                all.push((id, record(1, 0, &[named(homes[0], &name, 3), named(homes[1], &name, 3), attr(0x80, &[1; 100])])));
            }
            all.sort_by_key(|r| r.0);
            let mut found = Found::default();
            for (id, mut r) in all {
                found.read(id, &mut r, &table).unwrap();
            }
            let tree = build(r"C:\", table, vec![found]);
            (0..tree.len() as u32).filter(|&i| tree.name(i).ends_with(".dll") && tree.size(i) > 0).map(|i| tree.path(i)).collect::<std::collections::BTreeSet<_>>()
        };
        let before = scan(&[]);
        assert_eq!(before.len(), 30, "each counted once");
        // New folders and files take free places all over the index
        let new = [
            (30, record(3, 0, &[named(5, "A new folder", 3)])),
            (50, record(3, 0, &[named(40, "Inside", 3)])),
            (70, record(1, 0, &[named(60, "new.txt", 3), attr(0x80, &[1; 90])])),
            (190, record(3, 0, &[named(5, "Zed", 3)])),
            (191, record(1, 0, &[named(190, "last.txt", 3), attr(0x80, &[1; 90])])),
        ];
        assert_eq!(scan(&new), before);
    }

    #[test]
    fn a_whole_volume_is_read() {
        // One cluster with the boot sector, then an index of 32 records in two pieces
        let mut boot = vec![0u8; 4096];
        boot[3..11].copy_from_slice(b"NTFS    ");
        (boot[0x0C], boot[0x0D], boot[0x30], boot[0x40]) = (2, 8, 1, 0xF6);
        let mut index = vec![0; 80];
        (index[0], index[4], index[8], index[0x20]) = (0x80, 80, 1, 64);
        for at in [0x28, 0x30, 0x38] {
            index[at..at + 8].copy_from_slice(&(32u64 * 1024).to_le_bytes());
        }
        index[64..71].copy_from_slice(&[0x11, 4, 1, 0x11, 4, 5, 0]);
        let mut disk = boot;
        disk.extend(record(1, 0, &[index]));
        disk.resize(4096 + 16 * 1024, 0);
        disk.resize(6 * 4096, 0xEE); // something else in between
        let mut rest = vec![0; 16 * 1024];
        rest[14 * 1024..15 * 1024].copy_from_slice(&record(3, 0, &[named(5, "Games", 3)]));
        rest[15 * 1024..].copy_from_slice(&record(1, 0, &[named(30, "a.bin", 3), attr(0x80, &[1; 64])]));
        disk.extend(rest);
        let path = std::env::temp_dir().join(format!("blackdisk-volume-{}.img", std::process::id()));
        std::fs::write(&path, disk).unwrap();
        let tree = scan_volume(path.to_str().unwrap(), r"C:\", &Progress::default());
        std::fs::remove_file(&path).unwrap();
        let tree = tree.unwrap();
        assert_eq!((tree.path(2), tree.size(0), tree.files(0)), (r"C:\Games\a.bin".into(), 64, 1));
        assert!(scan_volume(r"C:\Windows\win.ini", r"C:\", &Progress::default()).is_none(), "not a drive");
    }

    #[test]
    fn nonsense_never_panics() {
        let table = Table::new(40);
        let good = record(1, 0, &[named(5, "a.txt", 3), attr(0x80, &[1; 100]), attr(0xC0, &[1; 8])]);
        let mut seed = 1u32;
        for _ in 0..200_000 {
            let mut r = good.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                r[(seed >> 8) as usize % 260] = (seed >> 24) as u8;
            }
            Found::default().read(30, &mut r, &table);
            decode_runs(&r[(seed as usize) % 200..]);
        }
    }
}
