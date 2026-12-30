//! Hands a tree from one process to another, for when only the other may read the drive.

use crate::Progress;
use crate::tree::{Dir, NONE, Node, Tree};
use std::io::{Read, Result, Write};
use std::sync::atomic::Ordering::Relaxed;

const START: &[u8; 8] = b"BLKDISK1";

/// Says how far a scan is. May be sent any number of times before the tree.
pub fn send_progress(out: &mut impl Write, progress: &Progress) -> Result<()> {
    numbers(out, &[0, progress.files.load(Relaxed), progress.bytes.load(Relaxed)])?;
    out.flush()
}

pub fn send(out: &mut impl Write, tree: &Tree) -> Result<()> {
    numbers(out, &[1, tree.unreadable as u64, tree.nodes.len() as u64, tree.dirs.len() as u64, tree.names.len() as u64])?;
    let mut part = Vec::with_capacity(1 << 16);
    for some in tree.nodes.chunks(4096) {
        part.clear();
        for n in some {
            part.extend_from_slice(&n.size.to_le_bytes());
            part.extend_from_slice(&n.name.to_le_bytes());
            part.extend_from_slice(&n.dir.to_le_bytes());
        }
        out.write_all(&part)?;
    }
    for some in tree.dirs.chunks(4096) {
        part.clear();
        for v in some.iter().flat_map(|d| [d.node, d.first, d.count, d.files]) {
            part.extend_from_slice(&v.to_le_bytes());
        }
        out.write_all(&part)?;
    }
    out.write_all(&tree.names)?;
    out.flush()
}

fn numbers(out: &mut impl Write, all: &[u64]) -> Result<()> {
    let mut bytes = START.to_vec();
    bytes.extend(all.iter().flat_map(|n| n.to_le_bytes()));
    out.write_all(&bytes)
}

/// `None` when the other side stopped, or sent something that isn't a tree.
pub fn receive(input: &mut impl Read, progress: &Progress) -> Option<Tree> {
    let mut number = [0; 8];
    let mut next = |input: &mut dyn Read| -> Option<u64> {
        input.read_exact(&mut number).ok()?;
        Some(u64::from_le_bytes(number))
    };
    loop {
        if next(input)? != u64::from_le_bytes(*START) {
            return None;
        }
        if next(input)? == 1 {
            break;
        }
        progress.files.store(next(input)?, Relaxed);
        progress.bytes.store(next(input)?, Relaxed);
    }
    let unreadable = next(input)? as u32;
    let [nodes, dirs, names] = [next(input)?, next(input)?, next(input)?].map(|n| u32::try_from(n).ok().map(|n| n as usize));
    let mut tree = Tree::new("");
    (tree.nodes, tree.dirs) = (Vec::new(), Vec::new());
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    // Not more than usual at first: a wrong number shouldn't take all memory
    tree.nodes.reserve_exact(nodes?.min(1 << 22));
    each(input, nodes?, |b| tree.nodes.push(Node { size: u32_at(b, 0) as u64 | (u32_at(b, 4) as u64) << 32, name: u32_at(b, 8), dir: u32_at(b, 12) }))?;
    tree.dirs.reserve_exact(dirs?.min(1 << 20));
    each(input, dirs?, |b| tree.dirs.push(Dir { node: u32_at(b, 0), first: u32_at(b, 4), count: u32_at(b, 8), files: u32_at(b, 12) }))?;
    tree.names = Vec::with_capacity(names?.min(1 << 26));
    input.take(names? as u64).read_to_end(&mut tree.names).ok().filter(|&n| Some(n) == names)?;
    tree.names.shrink_to_fit();

    // Every number leads somewhere, a folder and its entry point at each other, and
    // folders only hold what comes after them
    let named = |n: &Node| tree.names.get(n.name as usize..n.name as usize + 2).is_some_and(|l| n.name as usize + 2 + u16::from_le_bytes([l[0], l[1]]) as usize <= tree.names.len());
    let right = tree.nodes.first().is_some_and(|n| n.dir == 0)
        && (0u32..).zip(&tree.nodes).all(|(i, n)| named(n) && (n.dir == NONE || tree.dirs.get(n.dir as usize).is_some_and(|d| d.node == i)))
        && (0u32..).zip(&tree.dirs).all(|(i, d)| {
            let inside = tree.nodes.get(d.first as usize..(d.first as usize).saturating_add(d.count as usize));
            inside.is_some_and(|all| all.iter().all(|n| n.dir == NONE || n.dir > i))
        });
    if !right {
        return None;
    }
    tree.unreadable = unreadable;
    tree.received().then_some(tree)
}

/// Reads this many entries of 16 bytes.
fn each(input: &mut impl Read, mut count: usize, mut f: impl FnMut(&[u8])) -> Option<()> {
    let mut part = vec![0; 1 << 16];
    while count > 0 {
        let some = &mut part[..count.min(4096) * 16];
        input.read_exact(some).ok()?;
        some.chunks_exact(16).for_each(&mut f);
        count -= some.len() / 16;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_arrives_as_it_was_sent() {
        // Some files and folders that are always there
        let place = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("src");
        let sent = crate::scan(place.to_str().unwrap(), &Progress::default()).unwrap();
        let mut bytes = Vec::new();
        let state = Progress::default();
        state.files.store(7, Relaxed);
        send_progress(&mut bytes, &state).unwrap();
        send(&mut bytes, &sent).unwrap();
        let got = Progress::default();
        let tree = receive(&mut &bytes[..], &got).unwrap();
        assert_eq!(got.files.load(Relaxed), 7);
        assert!(tree.len() > 5 && tree.len() == sent.len() && tree.fast);
        for id in 0..tree.len() as u32 {
            assert_eq!((tree.path(id), tree.size(id), tree.files(id), tree.parent(id)), (sent.path(id), sent.size(id), sent.files(id), sent.parent(id)));
        }

        for cut in [0, 7, 8, 30, 60, bytes.len() / 2, bytes.len() - 1] {
            assert!(receive(&mut &bytes[..cut], &got).is_none(), "{cut}");
        }
        // Whatever comes in, it is refused or can be used without a crash
        let mut seed = 1u32;
        for _ in 0..3000 {
            let mut bad = bytes.clone();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = 32 + (seed >> 8) as usize % (bytes.len() - 32).min(4000);
            bad[at] = seed as u8;
            if let Some(t) = receive(&mut &bad[..], &got) {
                (0..t.len() as u32).for_each(|id| assert!(t.path(id).len() < 1 << 20));
            }
        }
    }
}
