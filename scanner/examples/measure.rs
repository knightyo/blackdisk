//! cargo run --release --example measure -- C:\
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

fn main() {
    let root = std::env::args().nth(1).unwrap_or(r"C:\".into());
    let progress = scanner::Progress::default();
    let start = Instant::now();
    let tree = match std::env::args().nth(2) {
        Some(threads) => scanner::scan_with(&root, &progress, threads.parse().unwrap()),
        None => scanner::scan(&root, &progress),
    }
    .unwrap();
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    println!("{root}: {} files, {:.1} GB on disk in {:.2} s", progress.files.load(Relaxed), gb(tree.size(0)), start.elapsed().as_secs_f64());
    println!("{} entries use {:.1} MB, {} folders unreadable", tree.len(), tree.memory() as f64 / 1e6, tree.unreadable);
    for id in tree.largest_children(0).into_iter().take(6) {
        println!("{:>9.2} GB  {:>8} files  entry {id}", gb(tree.size(id)), tree.files(id));
    }
    let start = Instant::now();
    let easy = tree.rebuildable(0);
    println!("easy to free: {} folders, {:.2} GB ({} ms)", easy.len(), gb(easy.iter().map(|&e| tree.size(e)).sum()), start.elapsed().as_millis());
    let start = Instant::now();
    println!("largest files: {} ({} ms)", tree.largest_files(150, |_| false, |_, _| true).len(), start.elapsed().as_millis());
}
