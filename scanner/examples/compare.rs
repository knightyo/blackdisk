//! Scans a drive both ways and reports every difference. Needs administrator rights.
//! compare.exe C:\ report.txt, or compare / report.txt
use scanner::{Progress, SEP, Tree};
use std::collections::HashMap;
use std::fmt::Write;
use std::time::Instant;

fn gb(b: u64) -> f64 {
    b as f64 / (1u64 << 30) as f64
}

fn files(t: &Tree) -> HashMap<String, u64> {
    let (mut all, mut stack) = (HashMap::new(), vec![(0, t.path(0).trim_end_matches(SEP).to_string())]);
    while let Some((n, path)) = stack.pop() {
        for c in t.children(n) {
            let sub = format!("{path}{SEP}{}", t.name(c));
            if t.is_dir(c) { stack.push((c, sub)) } else { all.insert(sub, t.size(c)); }
        }
    }
    all
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (root, file) = (args.next().unwrap(), args.next().unwrap());
    let mut out = String::new();
    if std::env::var("ONLY").is_ok_and(|o| o == "normal") {
        let start = Instant::now();
        let slow = scanner::scan_with(&root, &Progress::default(), 16).unwrap();
        std::fs::write(file, format!("normal: {:.2} s, {} files\n", start.elapsed().as_secs_f64(), slow.files(0))).unwrap();
        return;
    }
    for _ in 0..2 {
        let start = Instant::now();
        let entries = scanner::scan_fast(&root, &Progress::default()).map_or(0, |t| t.len());
        writeln!(out, "fast:   {:.3} s, {entries} entries", start.elapsed().as_secs_f64()).unwrap();
    }
    let start = Instant::now();
    match scanner::scan_fast(&root, &Progress::default()) {
        None => out.push_str("the fast scan was not possible\n"),
        Some(fast) => {
            writeln!(out, "fast:   {:.3} s, {} files, {:.2} GB", start.elapsed().as_secs_f64(), fast.files(0), gb(fast.size(0))).unwrap();
            let start = Instant::now();
            let slow = scanner::scan_with(&root, &Progress::default(), 16).unwrap();
            writeln!(out, "normal: {:.2} s, {} files, {:.2} GB, {} folders unreadable", start.elapsed().as_secs_f64(), slow.files(0), gb(slow.size(0)), slow.unreadable).unwrap();
            let (a, b) = (files(&fast), files(&slow));
            let mut list = [Vec::new(), Vec::new(), Vec::new()];
            for (p, &s) in &a {
                match b.get(p) {
                    None => list[0].push((s, p, 0)),
                    Some(&o) if o != s => list[2].push((s.abs_diff(o), p, o)),
                    _ => {}
                }
            }
            list[1].extend(b.iter().filter(|(p, _)| !a.contains_key(*p)).map(|(p, &s)| (s, p, 0)));
            let odd: Vec<_> = list[2].iter().filter(|x| x.2 != 0 && x.2 != x.0).collect();
            writeln!(out, "both see a size, but not the same: {} files, {:.3} GB", odd.len(), gb(odd.iter().map(|x| x.0).sum())).unwrap();
            for (d, p, o) in odd.iter().take(8) {
                writeln!(out, "    differs {d:>12} of {o:>14}  {p}").unwrap();
            }
            for (what, l) in ["only fast", "only normal", "other size"].iter().zip(&mut list) {
                l.sort_unstable_by(|x, y| y.cmp(x));
                writeln!(out, "{what}: {} files, {:.3} GB", l.len(), gb(l.iter().map(|x| x.0).sum())).unwrap();
                for (s, p, o) in l.iter().take(12) {
                    writeln!(out, "    {s:>14} {o:>14}  {p}").unwrap();
                }
            }
        }
    }
    std::fs::write(file, out).unwrap();
}