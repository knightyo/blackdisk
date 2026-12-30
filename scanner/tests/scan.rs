use scanner::{Progress, Snapshot, Tree, scan};
use std::fs;
use std::path::PathBuf;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("scanner-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        // The temp folder of a Mac is behind a link
        #[cfg(unix)]
        let path = fs::canonicalize(path).unwrap();
        Self(path)
    }
    fn file(&self, path: &str, size: usize) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7; size]).unwrap();
        self
    }
    fn scan(&self) -> Tree {
        scan(self.0.to_str().unwrap(), &Progress::default()).unwrap()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn find(tree: &Tree, path: &[&str]) -> u32 {
    path.iter().fold(0, |at, name| tree.children(at).find(|&c| tree.name(c) == *name).unwrap_or_else(|| panic!("{name} is missing")))
}

#[test]
fn sizes_add_up_and_paths_are_right() {
    let f = Folder::new("sums");
    f.file("a/big.bin", 300_000).file("a/deep/er/x.txt", 50_000).file("b/été 日本.txt", 20_000).file("empty.txt", 0);
    let t = f.scan();
    assert_eq!(t.files(0), 4);
    assert_eq!(t.size(0), t.children(0).map(|c| t.size(c)).sum::<u64>());
    assert!(t.size(0) >= 370_000 && t.size(0) < 420_000);
    for path in [&["a", "deep", "er", "x.txt"][..], &["b", "été 日本.txt"], &["empty.txt"]] {
        let id = find(&t, path);
        assert_eq!(t.path(id), f.0.join(path.join(std::path::MAIN_SEPARATOR_STR)).to_str().unwrap());
        assert!(fs::metadata(t.path(id)).is_ok());
        assert_eq!(t.find(&t.path(id)), Some(id));
    }
    assert_eq!(t.name(t.largest_children(0)[0]), "a");
    let files = t.largest_files(2, |_| false, |_, _| true);
    assert_eq!(files.iter().map(|&i| t.name(i)).collect::<Vec<_>>(), ["big.bin", "x.txt"]);
    let marked = t.largest_files(9, |folder| folder == "deep", |_, below| below);
    assert_eq!(marked.iter().map(|&i| t.name(i)).collect::<Vec<_>>(), ["x.txt"]);
}

#[test]
fn removing_and_restoring_updates_every_total() {
    let f = Folder::new("remove");
    f.file("a/b/one.bin", 90_000).file("a/two.bin", 40_000).file("three.bin", 10_000);
    let mut t = f.scan();
    let (all, b) = (t.size(0), find(&t, &["a", "b"]));
    let gone = t.remove(b);
    assert_eq!(t.files(0), 2);
    assert!(t.size(0) <= all - 90_000);
    assert!(!t.largest_files(9, |_| false, |_, _| true).iter().any(|&i| t.name(i) == "one.bin"));
    t.restore(&gone);
    t.restore(&gone); // a second time changes nothing
    assert_eq!((t.size(0), t.files(0)), (all, 3));
}

#[test]
fn links_are_not_followed() {
    let f = Folder::new("links");
    f.file("real/data.bin", 200_000);
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(f.0.join("link")).arg(f.0.join("real")).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        assert_eq!(f.scan().files(0), 1);
        let _ = fs::remove_dir(f.0.join("link")); // the link itself, before the cleanup
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(f.0.join("real"), f.0.join("link")).unwrap();
        let t = f.scan();
        // The link is a tiny file of its own
        assert!(t.files(0) == 2 && t.size(0) < 220_000 && !t.is_dir(find(&t, &["link"])));
        // Starting at a link shows where things really are
        let t = scan(f.0.join("link").to_str().unwrap(), &Progress::default()).unwrap();
        assert_eq!(t.path(find(&t, &["data.bin"])), f.0.join("real/data.bin").to_str().unwrap());
    }
}

#[cfg(windows)]
#[test]
fn paths_beyond_260_characters_work() {
    let f = Folder::new("long");
    let long = PathBuf::from(format!(r"\\?\{}", f.0.display())).join("d".repeat(120)).join("e".repeat(120));
    fs::create_dir_all(&long).unwrap();
    fs::write(long.join("x.bin"), vec![1; 30_000]).unwrap();
    assert_eq!(f.scan().files(0), 1);
    fs::remove_dir_all(format!(r"\\?\{}", f.0.display())).unwrap();
}

#[test]
fn only_real_build_folders_are_easy_to_free() {
    let f = Folder::new("easy");
    // The temp folder is inside AppData, where nothing may be suggested
    f.file("app/package.json", 10).file("app/node_modules/x/index.js", 50_000);
    let t = f.scan();
    if f.0.to_str().unwrap().to_ascii_lowercase().contains("\\appdata\\") {
        assert!(t.rebuildable(0).is_empty());
    }
}

#[test]
fn a_missing_folder_is_reported_not_a_crash() {
    let t = scan(r"C:\this folder does not exist", &Progress::default()).unwrap();
    assert!(t.is_empty() && t.unreadable == 1);
}

const MB: usize = 1 << 20;

/// (path below the folder, MB it grew by, many small things)
fn grown(before: &Snapshot, tree: &Tree) -> Vec<(String, u64, bool)> {
    let root = tree.path(0).len();
    before.grown(tree).iter().map(|g| (tree.path(g.id)[root..].replace('\\', "/"), g.by >> 20, g.spread)).collect()
}

#[test]
fn growth_is_found_where_it_happened() {
    let f = Folder::new("growth");
    f.file("keep/same.bin", 12 * MB).file("logs/app.log", 2 * MB).file("shrinks/big.bin", 40 * MB).file("many/a.bin", 2 * MB);
    let before = Snapshot::take(&f.scan());
    assert_eq!(grown(&before, &f.scan()), [], "nothing changed");

    f.file("logs/app.log", 32 * MB).file("shrinks/big.bin", MB).file("shrinks/new.bin", 15 * MB).file("game/data/one.pak", 50 * MB).file("game/two.pak", 11 * MB);
    for i in 0..24 {
        f.file(&format!("many/{i}.bin"), MB / 2);
    }
    let mut after = f.scan();
    let all = [("/game", 61, false), ("/logs/app.log", 30, false), ("/shrinks/new.bin", 15, false), ("/many", 12, true)].map(|(p, by, s)| (p.to_string(), by, s));
    assert_eq!(grown(&before, &after), all);

    // It survives being saved, and follows deletes
    let before = Snapshot::from_bytes(before.bytes().to_vec()).unwrap();
    assert_eq!(before.total() >> 20, 56);
    let game = find(&after, &["game"]);
    let removed = after.remove(game);
    assert_eq!(grown(&before, &after), all[1..]);
    after.restore(&removed);
    assert_eq!(grown(&before, &after), all);
}

#[test]
fn pieces_of_a_cache_become_one_row() {
    let f = Folder::new("pieces");
    f.file("cache/old.bin", 2 * MB).file("x.txt", 1);
    let before = Snapshot::take(&f.scan());
    for i in 0..12 {
        f.file(&format!("cache/{i}.bin"), 11 * MB);
    }
    f.file("film.mkv", 600 * MB);
    assert_eq!(grown(&before, &f.scan()), [("/film.mkv".into(), 600, false), ("/cache".into(), 132, true)]);
}

#[test]
fn damaged_snapshots_are_refused() {
    let f = Folder::new("damaged");
    f.file("a.bin", 3 * MB);
    let tree = f.scan();
    let good = Snapshot::take(&tree).bytes().to_vec();
    assert_eq!(good.len(), 16 + 12);
    assert!(Snapshot::from_bytes(Vec::new()).is_none());
    assert!(Snapshot::from_bytes(b"STGSIZE1".to_vec()).is_none());
    assert!(Snapshot::from_bytes(good[..good.len() - 1].to_vec()).is_none());
    // Right length but nonsense inside: any answer is fine, a crash isn't
    let mut bad = good;
    bad[8..].fill(0xFF);
    Snapshot::from_bytes(bad).unwrap().grown(&tree);
}

#[test]
fn a_file_with_several_names_always_counts_in_the_same_place() {
    let f = Folder::new("names");
    for i in 0..40 {
        f.file(&format!("store/part{i}/file.bin"), 11 * 4096).file(&format!("used{i}/x"), 1);
    }
    for i in 0..40 {
        fs::hard_link(f.0.join(format!("store/part{i}/file.bin")), f.0.join(format!("used{i}/file.bin"))).unwrap();
        // Two that are equally deep
        fs::hard_link(f.0.join(format!("store/part{i}/file.bin")), f.0.join(format!("used{}/other.bin", (i + 1) % 40))).unwrap();
    }
    let sizes = |t: &Tree| -> Vec<(String, u64)> {
        let mut all = Vec::new();
        t.each_file(|_| false, |id, _| all.push((t.path(id), t.size(id))));
        all.sort();
        all
    };
    let first = f.scan();
    assert_eq!(first.size(find(&first, &["store"])), 0, "the shorter path counts");
    assert_eq!(sizes(&first).iter().filter(|e| e.1 == 11 * 4096).count(), 40);
    for _ in 0..10 {
        assert_eq!(sizes(&f.scan()), sizes(&first));
    }
}

#[cfg(unix)]
#[test]
fn a_whole_drive_stays_on_that_drive() {
    let start = std::time::Instant::now();
    let t = scan("/", &Progress::default()).unwrap();
    println!("scanned in {:.1} s", start.elapsed().as_secs_f64());
    // A Mac has the system and your files on two volumes, and df only looks at one
    let volumes: &[&str] = if cfg!(target_os = "macos") { &["/", "/System/Volumes/Data"] } else { &["/"] };
    let df = std::process::Command::new("df").arg("-kP").args(volumes).output().unwrap();
    let used: u64 = String::from_utf8_lossy(&df.stdout).lines().skip(1).map(|l| l.split_whitespace().nth(2).unwrap().parse::<u64>().unwrap()).sum();
    println!("{} files, {} GB found, df says {} GB used, {} folders locked", t.files(0), t.size(0) >> 30, used >> 20, t.unreadable);
    assert!(t.files(0) > 10_000);
    assert!(t.size(0) >> 10 < used + used / 2, "something was counted twice");
    for elsewhere in ["/proc", "/sys", "/System/Volumes/Data"] {
        assert!(t.find(elsewhere).is_none_or(|id| t.files(id) == 0), "{elsewhere}");
    }
    let home = std::env::var("HOME").unwrap();
    assert!(t.find(&home).is_some_and(|id| t.files(id) > 0), "the home folder is part of it");
}
