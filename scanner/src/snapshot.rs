//! Remembers how big things were, to see later what grew.
//!
//! Only what takes up 1 MB or more is kept: 8 bytes that stand for its path and 4
//! for its size. There are no names in it, so it doesn't tell what is on the drive.

use crate::Tree;
use std::collections::HashMap;

/// Smaller things are left out. Something that is missing was smaller than this.
const SMALL: u64 = 1 << 20;
/// Growth below this isn't worth a row
pub const WORTH: u64 = 10 << 20;
const MAGIC: &[u8; 8] = b"STGSIZE1";
const HEAD: usize = 16;

/// FNV-1a over the path, one part at a time.
fn key(parent: u64, name: &str) -> u64 {
    let step = |h: u64, b: u8| (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    name.bytes().fold(step(parent, b'\\'), step)
}
const START: u64 = 0xcbf2_9ce4_8422_2325;

/// The size of everything big: first all keys in order, then a size for each.
pub struct Snapshot(Vec<u8>);

/// Something that takes up more space than before.
pub struct Grown {
    pub id: u32,
    pub by: u64,
    /// Not one thing but many small ones inside this folder
    pub spread: bool,
}

impl Snapshot {
    pub fn take(tree: &Tree) -> Self {
        let mut all = Vec::new();
        let mut stack = vec![(0, START)];
        while let Some((id, k)) = stack.pop() {
            for c in tree.children_from(id, SMALL) {
                let k = key(k, tree.name(c));
                all.push((k, tree.size(c) as f32)); // exact to 1 in 16 million
                if tree.is_dir(c) {
                    stack.push((c, k));
                }
            }
        }
        all.sort_unstable_by_key(|e| e.0);
        let mut bytes = Vec::with_capacity(HEAD + all.len() * 12);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&tree.size(0).to_le_bytes());
        bytes.extend(all.iter().flat_map(|e| e.0.to_le_bytes()));
        bytes.extend(all.iter().flat_map(|e| e.1.to_le_bytes()));
        Self(bytes)
    }

    /// `None` when these bytes are something else, or cut off.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        (bytes.starts_with(MAGIC) && bytes.len() >= HEAD && (bytes.len() - HEAD).is_multiple_of(12)).then_some(Self(bytes))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// Size of everything together
    pub fn total(&self) -> u64 {
        u64::from_le_bytes(self.0[8..HEAD].try_into().unwrap())
    }

    fn size(&self, key: u64) -> Option<u64> {
        let (keys, _) = self.0[HEAD..].as_chunks::<12>();
        let (keys, sizes) = self.0[HEAD..].split_at(keys.len() * 8);
        let (keys, sizes) = (keys.as_chunks::<8>().0, sizes.as_chunks::<4>().0);
        let at = keys.binary_search_by_key(&key, |k| u64::from_le_bytes(*k)).ok()?;
        Some(f32::from_le_bytes(sizes[at]) as u64)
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