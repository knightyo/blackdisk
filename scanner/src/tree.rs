use crate::SEP;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

/// Marks a node that is a file, not a folder.
pub const NONE: u32 = u32::MAX;

pub(crate) struct Node {
    pub size: u64,
    /// Where the name starts in `names`
    pub name: u32,
    /// Index into `dirs`, or NONE for a file
    pub dir: u32,
}

pub(crate) struct Dir {
    pub node: u32,
    pub first: u32,
    pub count: u32,
    pub files: u32,
}

/// Something taken out of the tree, with what is needed to put it back.
pub struct Removed {
    pub id: u32,
    size: u64,
    files: u32,
}

impl Removed {
    pub fn size(&self) -> u64 {
        self.size
    }
}

pub struct Tree {
    root: String,
    pub(crate) nodes: Vec<Node>,
    pub(crate) dirs: Vec<Dir>,
    /// Every name as UTF-8, each after its length in two bytes
    pub(crate) names: Vec<u8>,
    /// Folders ordered by where their entries start, to find a parent quickly
    order: Vec<u32>,
    gone: HashSet<u32>,
    pub unreadable: u32,
    /// Came from the file index, which shows more than Windows lets a program open
    pub fast: bool,
}

pub(crate) fn push_name(names: &mut Vec<u8>, name: impl Iterator<Item = u16> + Clone) {
    let at = names.len();
    names.extend_from_slice(&[0, 0]);
    if name.clone().all(|c| c < 128) {
        names.extend(name.map(|c| c as u8));
    } else {
        let mut utf8 = [0; 4];
        for c in char::decode_utf16(name) {
            names.extend_from_slice(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut utf8).as_bytes());
        }
    }
    let len = (names.len() - at - 2) as u16;
    names[at..at + 2].copy_from_slice(&len.to_le_bytes());
}

impl Tree {
    pub(crate) fn new(root: &str) -> Self {
        let mut names = Vec::new();
        push_name(&mut names, root.encode_utf16());
        Self {
            root: root.to_string(),
            nodes: vec![Node { size: 0, name: 0, dir: 0 }],
            dirs: vec![Dir { node: 0, first: 0, count: 0, files: 0 }],
            names,
            order: Vec::new(),
            gone: HashSet::new(),
            unreadable: 0,
            fast: false,
        }
    }

    pub(crate) fn finish(&mut self) {
        // A folder is always added after its parent, so going backwards
        // means every subfolder is already complete
        for i in (0..self.dirs.len()).rev() {
            let Dir { node, first, count, .. } = self.dirs[i];
            let (mut size, mut files) = (0, 0);
            for n in &self.nodes[first as usize..(first + count) as usize] {
                size += n.size;
                files += if n.dir == NONE { 1 } else { self.dirs[n.dir as usize].files };
            }
            self.nodes[node as usize].size = size;
            self.dirs[i].files = files;
        }
        // Largest first inside every folder
        for i in 0..self.dirs.len() {
            let Dir { first, count, .. } = self.dirs[i];
            let block = first as usize..(first + count) as usize;
            self.nodes[block.clone()].sort_unstable_by_key(|n| Reverse(n.size));
            for at in block {
                let dir = self.nodes[at].dir;
                if dir != NONE {
                    self.dirs[dir as usize].node = at as u32;
                }
            }
        }
        self.set_order();
        self.nodes.shrink_to_fit();
        self.dirs.shrink_to_fit();
        self.names.shrink_to_fit();
    }

    fn set_order(&mut self) {
        self.order = (0..self.dirs.len() as u32).filter(|&d| self.dirs[d as usize].count > 0).collect();
        self.order.sort_unstable_by_key(|&d| self.dirs[d as usize].first);
    }

    /// The rest of what `finish` does, for a tree that was finished somewhere else. False
    /// when the entries of the folders don't follow each other without gaps.
    pub(crate) fn received(&mut self) -> bool {
        self.root = self.name(0).to_string();
        self.fast = true;
        self.set_order();
        let end = self.order.iter().map(|&d| &self.dirs[d as usize]).try_fold(1, |at, d| (d.first == at).then_some(at + d.count));
        end == Some(self.nodes.len() as u32)
    }

    pub fn contains(&self, id: u32) -> bool {
        (id as usize) < self.nodes.len()
    }

    /// Still there: neither it nor a folder it is in was deleted.
    pub fn exists(&self, id: u32) -> bool {
        self.contains(id) && (self.gone.is_empty() || !self.trail(id).iter().any(|n| self.gone.contains(n)))
    }

    pub fn name(&self, id: u32) -> &str {
        let at = self.nodes[id as usize].name as usize;
        let len = u16::from_le_bytes([self.names[at], self.names[at + 1]]) as usize;
        std::str::from_utf8(&self.names[at + 2..at + 2 + len]).unwrap_or("?")
    }

    pub fn size(&self, id: u32) -> u64 {
        self.nodes[id as usize].size
    }

    pub fn is_dir(&self, id: u32) -> bool {
        self.nodes[id as usize].dir != NONE
    }

    pub fn files(&self, id: u32) -> u32 {
        match self.nodes[id as usize].dir {
            NONE => 1,
            d => self.dirs[d as usize].files,
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() < 2
    }

    /// Bytes held in memory by this tree.
    pub fn memory(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.dirs.capacity() * size_of::<Dir>() + self.names.capacity() + self.order.capacity() * 4
    }

    pub fn children(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let range = match self.nodes[id as usize].dir {
            NONE => 0..0,
            d => self.dirs[d as usize].first..self.dirs[d as usize].first + self.dirs[d as usize].count,
        };
        range.filter(|c| !self.gone.contains(c))
    }

    /// Children of at least this size, which comes before the smaller ones.
    pub(crate) fn children_from(&self, id: u32, least: u64) -> impl Iterator<Item = u32> + '_ {
        // Deleting changes sizes but not the order, so then all have to be looked at
        let ordered = self.gone.is_empty();
        self.children(id).take_while(move |&c| !ordered || self.size(c) >= least).filter(move |&c| self.size(c) >= least)
    }

    /// Children that take up space, largest first (sizes change after a delete).
    pub fn largest_children(&self, id: u32) -> Vec<u32> {
        let mut list: Vec<u32> = self.children(id).filter(|&c| self.size(c) > 0).collect();
        list.sort_by_key(|&c| Reverse(self.size(c)));
        list
    }

    pub fn parent(&self, id: u32) -> Option<u32> {
        if id == 0 {
            return None;
        }
        let i = self.order.partition_point(|&d| self.dirs[d as usize].first <= id);
        Some(self.dirs[self.order[i - 1] as usize].node)
    }

    /// From the root down to `id`, both included.
    pub fn trail(&self, id: u32) -> Vec<u32> {
        let mut trail = vec![id];
        while let Some(p) = self.parent(trail[trail.len() - 1]) {
            trail.push(p);
        }
        trail.reverse();
        trail
    }

    pub fn path(&self, id: u32) -> String {
        let mut path = self.root.trim_end_matches(SEP).to_string();
        for &n in &self.trail(id)[1..] {
            path.push(SEP);
            path.push_str(self.name(n));
        }
        if id == 0 { self.root.clone() } else { path }
    }

    /// The entry with this path, if it was scanned.
    pub fn find(&self, path: &str) -> Option<u32> {
        let rest = path.strip_prefix(self.root.trim_end_matches(SEP))?;
        if !rest.is_empty() && !rest.starts_with(SEP) {
            return None;
        }
        rest.split(SEP).filter(|p| !p.is_empty()).try_fold(0, |at, part| self.children(at).find(|&c| self.name(c) == part))
    }

    /// Visits every file that takes up space. The flag tells whether it is
    /// somewhere below a folder whose name is accepted by `mark`.
    pub fn each_file(&self, mark: impl Fn(&str) -> bool, mut f: impl FnMut(u32, bool)) {
        let mut stack = vec![(0, false)];
        while let Some((n, marked)) = stack.pop() {
            for c in self.children(n) {
                if self.size(c) == 0 {
                    continue;
                }
                if self.is_dir(c) { stack.push((c, marked || mark(self.name(c)))) } else { f(c, marked) }
            }
        }
    }

    /// The `limit` largest files accepted by `keep`, largest first.
    pub fn largest_files(&self, limit: usize, mark: impl Fn(&str) -> bool, keep: impl Fn(&str, bool) -> bool) -> Vec<u32> {
        let mut heap: BinaryHeap<Reverse<(u64, u32)>> = BinaryHeap::with_capacity(limit + 1);
        self.each_file(mark, |id, marked| {
            let size = self.size(id);
            if (heap.len() < limit || heap.peek().is_some_and(|m| size > m.0.0)) && keep(self.name(id), marked) {
                heap.push(Reverse((size, id)));
                if heap.len() > limit {
                    heap.pop();
                }
            }
        });
        heap.into_sorted_vec().into_iter().map(|r| r.0.1).collect()
    }

    /// Folders below `id` that can be removed without losing anything.
    pub fn rebuildable(&self, id: u32) -> Vec<u32> {
        let mut found = Vec::new();
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            for c in self.children(n).filter(|&c| self.is_dir(c) && self.size(c) > 0) {
                let beside = |name: &str| self.children(n).any(|s| !self.is_dir(s) && self.name(s).eq_ignore_ascii_case(name));
                if crate::is_rebuildable(self, c, beside) { found.push(c) } else { stack.push(c) }
            }
        }
        found.sort_by_key(|&c| Reverse(self.size(c)));
        found
    }

    /// Takes an entry out of the tree and out of the totals above it.
    pub fn remove(&mut self, id: u32) -> Removed {
        let removed = Removed { id, size: self.size(id), files: self.files(id) };
        for p in self.trail(id).into_iter().rev().skip(1) {
            self.nodes[p as usize].size -= removed.size;
            let dir = self.nodes[p as usize].dir as usize;
            self.dirs[dir].files -= removed.files;
        }
        self.gone.insert(id);
        removed
    }

    pub fn restore(&mut self, removed: &Removed) {
        if !self.gone.remove(&removed.id) {
            return;
        }
        for p in self.trail(removed.id).into_iter().rev().skip(1) {
            self.nodes[p as usize].size += removed.size;
            let dir = self.nodes[p as usize].dir as usize;
            self.dirs[dir].files += removed.files;
        }
    }
}
