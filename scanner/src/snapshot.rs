//! Remembers how big things were, to see later what changed.
//!
//! Only what takes up 1 MB or more is kept, with its name and the folder it was in.
//! Scans from before version 0.1.5 have no names, only a code for each path. They still
//! show what grew, but can't be drawn.

use crate::Tree;
use std::collections::HashMap;

/// Smaller things are left out. Something that is missing was smaller than this.
const SMALL: u64 = 1 << 20;
/// Growth below this isn't worth a row
pub const WORTH: u64 = 10 << 20;
const NAMELESS: &[u8; 8] = b"STGSIZE1";
const MAGIC: &[u8; 8] = b"STGSIZE2";
const HEAD: usize = 16;
/// Set in the length of a name when it belongs to a folder
const FOLDER: u16 = 0x8000;

/// FNV-1a over the path, one part at a time.
fn key(parent: u64, name: &str) -> u64 {
    let step = |h: u64, b: u8| (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    name.bytes().fold(step(parent, b'\\'), step)
}
const START: u64 = 0xcbf2_9ce4_8422_2325;

struct Entry {
    /// Stands for its path
    key: u64,
    size: u64,
    /// Place of its folder in the list, 0 for the folder that was scanned
    parent: u32,
    /// Where its name starts
    name: u32,
}

/// The size of everything big. The first entry is the scanned folder itself, a folder
/// always comes before what is in it, and what is in it sits next to each other.
pub struct Snapshot {
    entries: Vec<Entry>,
    /// Each after its length in two bytes
    names: Vec<u8>,
    /// Entries in the order of their keys
    order: Vec<u32>,
}

/// Something that takes up more space than before.
pub struct Grown {
    pub id: u32,
    pub by: u64,
    /// Not one thing but many small ones inside this folder
    pub spread: bool,
}

impl Snapshot {
    fn new(total: u64) -> Self {
        Self { entries: vec![Entry { key: START, size: total, parent: 0, name: 0 }], names: FOLDER.to_le_bytes().to_vec(), order: Vec::new() }
    }

    fn push(&mut self, parent: u32, name: &str, dir: bool, size: u64) {
        // No drive is larger, and damaged numbers would not fit together
        let size = size.min(1 << 52);
        let at = self.names.len() as u32;
        let len = name.len().min(FOLDER as usize - 1);
        self.names.extend((len as u16 | if dir { FOLDER } else { 0 }).to_le_bytes());
        self.names.extend(&name.as_bytes()[..len]);
        self.entries.push(Entry { key: key(self.entries[parent as usize].key, name), size, parent, name: at });
    }

    fn sorted(mut self) -> Self {
        self.order = (0..self.entries.len() as u32).collect();
        self.order.sort_unstable_by_key(|&i| self.entries[i as usize].key);
        self
    }

    pub fn take(tree: &Tree) -> Self {
        let mut all = Self::new(tree.size(0));
        let mut stack = vec![(0, 0)];
        while let Some((id, at)) = stack.pop() {
            for c in tree.children_from(id, SMALL) {
                if tree.is_dir(c) {
                    stack.push((c, all.entries.len() as u32));
                }
                // As exact as it is saved: 1 in 16 million
                all.push(at, tree.name(c), tree.is_dir(c), tree.size(c) as f32 as u64);
            }
        }
        all.sorted()
    }

    /// `None` when these bytes are something else, or cut off.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let total = u64::from_le_bytes(bytes.get(8..HEAD)?.try_into().ok()?).min(1 << 52);
        let (mut all, mut rest) = (Self::new(total), &bytes[HEAD..]);
        if bytes.starts_with(NAMELESS) {
            // First all keys, then all sizes
            let count = rest.len().is_multiple_of(12).then_some(rest.len() / 12)?;
            let (keys, sizes) = rest.split_at(count * 8);
            all.names.clear();
            let pairs = keys.as_chunks::<8>().0.iter().zip(sizes.as_chunks::<4>().0);
            all.entries.extend(pairs.map(|(k, s)| Entry { key: u64::from_le_bytes(*k), size: f32::from_le_bytes(*s) as u64, parent: 0, name: 0 }));
            return Some(all.sorted());
        }
        if !bytes.starts_with(MAGIC) {
            return None;
        }
        // Folders of which the contents have started
        let (mut last, mut started) = (u32::MAX, std::collections::HashSet::new());
        while !rest.is_empty() {
            let (head, after) = rest.split_first_chunk::<10>()?;
            let [a, b, c, d, e, f, g, h, i, j] = *head;
            let (parent, size, len) = (u32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h]), u16::from_le_bytes([i, j]));
            let (name, after) = after.split_at_checked((len & !FOLDER) as usize)?;
            // The folder has to be there already, and its contents have to follow each other
            if parent as usize >= all.entries.len() || !all.is_dir(parent) || (parent != last && !started.insert(parent)) {
                return None;
            }
            last = parent;
            all.push(parent, std::str::from_utf8(name).ok()?, len & FOLDER != 0, size as u64);
            rest = after;
        }
        Some(all.sorted())
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEAD + self.entries.len() * 8 + self.names.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.total().to_le_bytes());
        for (i, e) in self.entries.iter().enumerate().skip(1) {
            bytes.extend(e.parent.to_le_bytes());
            bytes.extend((e.size as f32).to_le_bytes());
            let end = self.entries.get(i + 1).map_or(self.names.len(), |next| next.name as usize);
            bytes.extend_from_slice(&self.names[e.name as usize..end]);
        }
        bytes
    }

    /// Whether these bytes are the start of a scan with names in it.
    pub fn has_names(start: &[u8]) -> bool {
        start.starts_with(MAGIC)
    }

    /// Size of everything together
    pub fn total(&self) -> u64 {
        self.entries[0].size
    }

    fn length(&self, at: u32) -> u16 {
        let at = self.entries[at as usize].name as usize;
        self.names.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn is_dir(&self, at: u32) -> bool {
        self.length(at) & FOLDER != 0
    }
    fn name(&self, at: u32) -> &str {
        let start = self.entries[at as usize].name as usize + 2;
        std::str::from_utf8(&self.names[start..start + (self.length(at) & !FOLDER) as usize]).unwrap_or("?")
    }

    fn size(&self, key: u64) -> Option<u64> {
        let at = self.order.binary_search_by_key(&key, |&i| self.entries[i as usize].key).ok()?;
        Some(self.entries[self.order[at] as usize].size)
    }

    /// What in `tree` takes up more space than back then, most first. No growth is
    /// counted twice: a folder is only named for what its named contents don't explain.
    pub fn grown(&self, tree: &Tree) -> Vec<Grown> {
        let mut rows = Vec::new();
        let mut stack = vec![(0, START, self.total())];
        while let Some((id, k, was)) = stack.pop() {
            let mut rest = tree.size(id) as i64 - was as i64;
            for c in tree.children_from(id, SMALL) {
                let k = key(k, tree.name(c));
                let was = self.size(k);
                let by = tree.size(c) as i64 - was.unwrap_or(0) as i64;
                rest -= by;
                match was {
                    Some(was) if tree.is_dir(c) => stack.push((c, k, was)),
                    _ if by >= WORTH as i64 => rows.push(Grown { id: c, by: by as u64, spread: false }),
                    _ => rest += by.max(0),
                }
            }
            if rest >= WORTH as i64 {
                rows.push(Grown { id, by: rest as u64, spread: true });
            }
        }
        group(tree, &mut rows);
        rows.sort_unstable_by_key(|r| (std::cmp::Reverse(r.by), r.id));
        rows
    }
}

/// Many small rows from the same folder, such as the pieces of a cache, become one.
fn group(tree: &Tree, rows: &mut Vec<Grown>) {
    let minor = rows.iter().map(|r| r.by).sum::<u64>() / 50;
    let home = |r: &Grown| if r.by < minor { tree.parent(r.id).filter(|&p| p != 0) } else { None };
    loop {
        let mut folders: HashMap<u32, (u32, u64)> = HashMap::new();
        for r in rows.iter() {
            if let Some(p) = home(r) {
                let f = folders.entry(p).or_default();
                f.0 += 1;
                f.1 += r.by;
            }
        }
        folders.retain(|_, f| f.0 > 8);
        if folders.is_empty() {
            return;
        }
        rows.retain(|r| home(r).is_none_or(|p| !folders.contains_key(&p)));
        // The folder may have a row of its own already
        for r in rows.iter_mut() {
            if let Some((_, by)) = folders.remove(&r.id) {
                r.by += by;
                r.spread = true;
            }
        }
        rows.extend(folders.into_iter().map(|(id, (_, by))| Grown { id, by, spread: true }));
    }
}

/// Something in one of two scans, or in both.
pub struct Change {
    pub name: String,
    pub dir: bool,
    pub was: u64,
    pub now: u64,
    /// How much room it gets in a drawing of both scans: also what is gone has to be seen
    pub weight: u64,
    parent: u32,
    first: u32,
    count: u32,
}

/// Two scans of the same place next to each other. Number 0 is the scanned folder.
pub struct Changes(Vec<Change>);

impl std::ops::Index<u32> for Changes {
    type Output = Change;
    fn index(&self, id: u32) -> &Change {
        &self.0[id as usize]
    }
}

impl Changes {
    pub fn between(old: &Snapshot, new: &Snapshot) -> Self {
        // Where the contents of each folder start
        let blocks = |s: &Snapshot| {
            let mut all = vec![(0u32, 0u32); s.entries.len()];
            for (i, e) in s.entries.iter().enumerate().skip(1) {
                let block = &mut all[e.parent as usize];
                *block = (if block.1 == 0 { i as u32 } else { block.0 }, i as u32 + 1);
            }
            all
        };
        let (before, after) = (blocks(old), blocks(new));
        let change = |name: &str, dir, was, now, parent| Change { name: name.into(), dir, was, now, weight: 0, parent, first: 0, count: 0 };
        let mut all = vec![change("", true, old.total(), new.total(), 0)];
        // The same thing in both scans, from the top down
        let mut pairs: Vec<(Option<u32>, Option<u32>)> = vec![(Some(0), Some(0))];
        let mut at = 0;
        while at < pairs.len() {
            let (a, b) = pairs[at];
            let first = all.len() as u32;
            let mut gone: HashMap<&str, u32> = a.into_iter().flat_map(|a| before[a as usize].0..before[a as usize].1).map(|i| (old.name(i), i)).collect();
            for i in b.into_iter().flat_map(|b| after[b as usize].0..after[b as usize].1) {
                let was = gone.remove(new.name(i));
                all.push(change(new.name(i), new.is_dir(i), was.map_or(0, |w| old.entries[w as usize].size), new.entries[i as usize].size, at as u32));
                pairs.push((was, Some(i)));
            }
            let mut gone: Vec<u32> = gone.into_values().collect();
            gone.sort_unstable();
            for i in gone {
                all.push(change(old.name(i), old.is_dir(i), old.entries[i as usize].size, 0, at as u32));
                pairs.push((Some(i), None));
            }
            (all[at].first, all[at].count) = (first, all.len() as u32 - first);
            at += 1;
        }
        // Every folder comes before its contents, so backwards those are done first
        let mut changes = Self(all);
        for i in (0..changes.0.len() as u32).rev() {
            let inside = changes.inside(i).fold(0u64, |sum, c| sum.saturating_add(changes[c].weight));
            changes.0[i as usize].weight = inside.saturating_add(changes.small(i));
        }
        changes
    }

    pub fn contains(&self, id: u32) -> bool {
        (id as usize) < self.0.len()
    }

    pub fn inside(&self, id: u32) -> std::ops::Range<u32> {
        self[id].first..self[id].first + self[id].count
    }

    /// Room for everything in a folder that was too small to remember, or for a file itself.
    pub fn small(&self, id: u32) -> u64 {
        let rest = |size: fn(&Change) -> u64| size(&self[id]).saturating_sub(self.inside(id).fold(0, |sum, c| sum.saturating_add(size(&self[c]))));
        rest(|c| c.was).max(rest(|c| c.now))
    }

    /// Follows names from the top.
    pub fn find<'a>(&self, names: impl Iterator<Item = &'a str>) -> Option<u32> {
        let mut names = names;
        names.try_fold(0, |at, name| self.inside(at).find(|&c| self[c].name == name))
    }

    /// From the top down to `id`, both included.
    pub fn trail(&self, id: u32) -> Vec<u32> {
        let mut trail = vec![id];
        while trail[trail.len() - 1] != 0 {
            trail.push(self[trail[trail.len() - 1]].parent);
        }
        trail.reverse();
        trail
    }
}
