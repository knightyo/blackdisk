//! Which files are someone's own. Copies and old files are only looked for among those:
//! programs and games have both on purpose, and break without them.

use crate::protect::is_protected;
use crate::{is_game_library, system};
use scanner::{SEP, Tree};
use std::collections::HashSet;

/// Folders that belong to a program, wherever they are.
const NOT_MINE: &[&str] = &["appdata", "node_modules", "windowsapps", "site-packages", "__pycache__", "lost+found", "system volume information", "onedrivetemp", "curseforge"];
/// The same at the top of a drive.
const AT_THE_TOP: &[&str] = if cfg!(windows) {
    &["windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msocache", "intel", "amd", "nvidia"]
} else {
    &["applications", "bin", "boot", "cores", "dev", "efi", "etc", "lib", "lib32", "lib64", "library", "nix", "opt", "private", "proc", "root", "run", "sbin", "snap", "srv", "sys", "system", "tmp", "usr", "var"]
};
/// What a Mac shows as one file, although it is a folder.
const PACKAGES: &[&str] = &[".app", ".framework", ".bundle", ".photoslibrary", ".musiclibrary", ".tvlibrary", ".fcpbundle", ".logicx", ".xcodeproj"];
/// Everything ends up in these, also a program that was only unpacked.
const ANYTHING: &[&str] = &["downloads", "desktop", "documents", "videos", "pictures", "music", "onedrive", "dropbox"];

fn is_program(tree: &Tree, id: u32, name: &str, path: &str, top: bool, installed: &HashSet<String>) -> bool {
    let lower = name.to_lowercase();
    if lower.starts_with(['.', '$']) || NOT_MINE.contains(&&*lower) || (top && AT_THE_TOP.contains(&&*lower)) || is_game_library(name) {
        return true;
    }
    if cfg!(target_os = "macos") && (lower == "library" || PACKAGES.iter().any(|p| lower.ends_with(p))) {
        return true;
    }
    if installed.contains(&path.to_lowercase()) {
        return true;
    }
    // Something that runs next to the parts it needs, or what a compiler made
    let (mut runs, mut parts, mut built) = (false, false, false);
    for c in tree.children(id).filter(|&c| !tree.is_dir(c)) {
        let n = tree.name(c);
        let ends = |e: &str| n.len() > e.len() && n.as_bytes()[n.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes());
        runs |= ends(".exe");
        parts |= ends(".dll");
        built |= n == "CACHEDIR.TAG";
    }
    built || (runs && parts && !ANYTHING.contains(&&*lower))
}

/// Someone's own files that take up at least `least`, in no order. `installed` are the
/// folders of programs, in small letters.
pub fn files(tree: &Tree, least: u64, installed: &HashSet<String>) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    let mut stack = vec![(0, tree.path(0))];
    while let Some((id, path)) = stack.pop() {
        let top = id == 0 && system::is_drive(&path);
        for c in tree.children(id).filter(|&c| tree.size(c) >= least) {
            let name = tree.name(c);
            let path = format!("{}{SEP}{name}", path.trim_end_matches(SEP));
            if !tree.is_dir(c) {
                if !is_protected(&path) {
                    found.push((c, path));
                }
            } else if !is_program(tree, c, name, &path, top, installed) {
                stack.push((c, path));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_and_games_are_left_alone() {
        // The usual temporary folder of a Mac is inside /var, where nothing may be deleted
        let temp = if cfg!(target_os = "macos") { "/private/tmp".into() } else { std::env::temp_dir() };
        let root = temp.join(format!("blackdisk-mine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mine = ["Videos/film.mkv", "Downloads/setup.exe", "Downloads/part.dll", "Downloads/big.iso", "tools/only.exe", "photos/2024/a.raw"];
        let not = ["steamapps/common/game/data.pak", "player/player.exe", "player/codec.dll", "player/sounds/a.wav", ".cache/x.bin", "code/node_modules/a/b.js", "build/CACHEDIR.TAG", "build/out/app.bin", "Special/data.bin", "AppData/x.bin"];
        for f in mine.iter().chain(&not).chain(&["small.txt"]) {
            let path = root.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![1; if *f == "small.txt" { 10 } else { 70_000 }]).unwrap();
        }
        let tree = scanner::scan(root.to_str().unwrap(), &Default::default()).unwrap();
        let special = root.join("Special").to_str().unwrap().to_lowercase();
        let mut found: Vec<String> = files(&tree, 50_000, &HashSet::from([special])).into_iter().map(|f| {
            assert_eq!(tree.path(f.0), f.1);
            f.1[root.to_str().unwrap().len() + 1..].replace('\\', "/")
        }).collect();
        found.sort();
        let mut mine = mine.map(String::from).to_vec();
        mine.sort();
        assert_eq!(found, mine);
        std::fs::remove_dir_all(root).unwrap();
    }
}
