//! Writes an NTFS image with only a file index in it, to time the fast scan without
//! administrator rights, then scans it a few times.
//! cargo run --release --example fake_drive -- fake.img 1200000
use std::io::{BufWriter, Write};
use std::time::Instant;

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

fn on_disk(kind: u32, bytes: u64, cluster: u32, clusters: u32) -> Vec<u8> {
    let mut a = vec![0; 80];
    a[..4].copy_from_slice(&kind.to_le_bytes());
    a[4] = 80;
    a[8] = 1;
    a[0x20] = 64;
    for at in [0x28, 0x30, 0x38] {
        a[at..at + 8].copy_from_slice(&bytes.to_le_bytes());
    }
    a[64] = 0x44;
    a[65..69].copy_from_slice(&clusters.to_le_bytes());
    a[69..73].copy_from_slice(&cluster.to_le_bytes());
    a
}

fn record(state: u16, list: &[Vec<u8>]) -> [u8; 1024] {
    let mut r = [0; 1024];
    r[..4].copy_from_slice(b"FILE");
    (r[4], r[6], r[0x14], r[0x16]) = (0x30, 3, 0x38, state as u8);
    let mut at = 0x38;
    for a in list {
        r[at..at + a.len()].copy_from_slice(a);
        at += a.len();
    }
    r[at..at + 4].fill(0xFF);
    for i in 1..3 {
        let end = i * 512 - 2;
        (r[0x30 + i * 2], r[0x31 + i * 2]) = (r[end], r[end + 1]);
        r[end..end + 2].fill(0);
    }
    r
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (path, count) = (args.next().unwrap(), args.next().unwrap().parse::<u32>().unwrap());
    let mut out = BufWriter::with_capacity(1 << 22, std::fs::File::create(&path).unwrap());
    let mut boot = [0u8; 4096];
    boot[3..11].copy_from_slice(b"NTFS    ");
    (boot[0x0C], boot[0x0D], boot[0x30], boot[0x40]) = (2, 8, 1, 0xF6);
    out.write_all(&boot).unwrap();
    let mut seed = 7u64;
    let mut random = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let mut folders = vec![5u32];
    for id in 0..count {
        let r = if id == 0 {
            record(1, &[on_disk(0x80, count as u64 * 1024, 1, count / 4)])
        } else if id < 24 || random(100) < 15 {
            record(0, &[])
        } else {
            let folder = random(6) == 0;
            // Files are mostly close to their folder in the index, but not always
            let near = (folders.len() as u64).min(if random(4) == 0 { 1 << 30 } else { 40 });
            let parent = folders[folders.len() - 1 - random(near) as usize];
            let name = format!("{}{:x}.{}", ["index-", "chunk_", "Microsoft.Windows.Common-", "a"][random(4) as usize], random(1 << 40), ["js", "dll", "json", "manifest"][random(4) as usize]);
            let mut v = vec![0; 0x42];
            v[..4].copy_from_slice(&parent.to_le_bytes());
            v[0x40] = name.len() as u8;
            v[0x41] = 1;
            v.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            if folder {
                folders.push(id);
                record(3, &[attr(0x10, &[0; 72]), attr(0x30, &v), attr(0x90, &[0; 200])])
            } else {
                record(1, &[attr(0x10, &[0; 72]), attr(0x30, &v), on_disk(0x80, (1 + random(400)) * 4096, 9, 1)])
            }
        };
        out.write_all(&r).unwrap();
    }
    out.into_inner().unwrap().sync_all().unwrap();
    for _ in 0..4 {
        let start = Instant::now();
        let tree = scanner::scan_volume(&path, r"C:\", &scanner::Progress::default()).unwrap();
        let took = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let easy = tree.rebuildable(0).len();
        println!("{took:.3} s, {} files, {:.2} GB, {} entries, easy to free {easy} in {} ms", tree.files(0), tree.size(0) as f64 / (1u64 << 30) as f64, tree.len(), start.elapsed().as_millis());
    }
}