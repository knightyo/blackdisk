//! The programs and games Windows knows, how big they are, and their own uninstallers.

use crate::protect::is_protected;
use crate::registry::{Root, keys, number, text};
use crate::system;
use scanner::Tree;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Where Windows keeps the list, with a letter for each place.
const PLACES: [(&str, Root, &str); 3] = [
    ("a", Root::Everyone, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("b", Root::Everyone, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("c", Root::Mine, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

#[derive(Serialize, Debug)]
pub struct Installed {
    /// Which entry it is: the letter of its place and its name there
    key: String,
    name: String,
    by: String,
    /// `None` when nobody knows
    size: Option<u64>,
    /// The size is what the program says itself, not what was measured
    about: bool,
    /// Its folder, when that was scanned
    id: Option<u32>,
    path: String,
}

/// The folder of a program, without a trailing `\` or quotes. Nothing when it is a
/// folder that isn't only for that program.
fn own_folder(place: &str) -> Option<String> {
    let path = place.trim().trim_matches('"').replace('/', r"\");
    let path = path.trim_end_matches('\\');
    let shared = [r"\common files", r"\package cache", r"\installshield installation information", r"\steamapps\common"].iter().any(|s| path.to_lowercase().ends_with(s));
    // Three parts at least: `C:\Games` can hold anything
    (path.split('\\').count() > 2 && !shared && !is_protected(path)).then(|| path.to_string())
}

struct Entry {
    key: String,
    name: String,
    by: String,
    told: Option<u64>,
    folder: Option<String>,
}

fn entries() -> Vec<Entry> {
    let own = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_str()?.to_lowercase()));
    let mut all = Vec::new();
    for (letter, root, place) in PLACES {
        for key in keys(root, place) {
            let path = format!(r"{place}\{key}");
            let get = |name: &str| text(root, &path, name).filter(|t| !t.trim().is_empty());
            // Parts of something else and updates have no row in the list of Windows either
            let (Some(name), Some(_)) = (get("DisplayName"), get("UninstallString")) else { continue };
            if number(root, &path, "SystemComponent") == Some(1) || get("ParentKeyName").is_some() {
                continue;
            }
            let folder = get("InstallLocation").and_then(|l| own_folder(&l));
            if folder.is_some() && folder.as_ref().map(|f| f.to_lowercase()) == own {
                continue; // Blackdisk itself
            }
            all.push(Entry { key: format!("{letter}{key}"), name: name.trim().into(), by: get("Publisher").unwrap_or_default().trim().into(), told: number(root, &path, "EstimatedSize").filter(|&s| s > 0).map(|s| s as u64 * 1024), folder });
        }
    }
    // Some programs are there twice, for 32 and 64 bits
    let mut seen = HashSet::new();
    all.retain(|e| seen.insert((e.name.to_lowercase(), e.folder.as_ref().map(|f| f.to_lowercase()))));
    all
}

/// Folders of all programs, in small letters.
pub fn folders() -> HashSet<String> {
    entries().into_iter().filter_map(|e| Some(e.folder?.to_lowercase())).collect()
}

/// Every program, largest first. What was scanned is measured, for the rest the program's
/// own word counts.
pub fn list(tree: Option<&Tree>) -> Vec<Installed> {
    let all = entries();
    // Steam is in the same folder as its games, and those have rows of their own
    let mut measured: HashMap<String, (u32, u64)> = HashMap::new();
    if let Some(tree) = tree {
        for folder in all.iter().filter_map(|e| e.folder.as_ref()) {
            if let Some(id) = find(tree, folder).filter(|&id| tree.exists(id) && tree.is_dir(id)) {
                measured.insert(folder.to_lowercase(), (id, tree.size(id)));
            }
        }
        let mut order: Vec<String> = measured.keys().cloned().collect();
        // The deepest first, so every folder is taken off once, from the nearest one above
        order.sort_by_key(|f| std::cmp::Reverse(f.len()));
        for folder in order {
            let whole = tree.size(measured[&folder].0);
            let above = Path::new(&folder).ancestors().skip(1).filter_map(|a| a.to_str()).find(|a| measured.contains_key(*a)).map(String::from);
            if let Some(above) = above.and_then(|a| measured.get_mut(&a)) {
                above.1 = above.1.saturating_sub(whole);
            }
        }
    }
    let mut out: Vec<Installed> = all
        .into_iter()
        .map(|e| {
            let found = e.folder.as_ref().and_then(|f| measured.get(&f.to_lowercase()));
            Installed { key: e.key, name: e.name, by: e.by, size: found.map(|f| f.1).or(e.told), about: found.is_none(), id: found.map(|f| f.0), path: e.folder.unwrap_or_default() }
        })
        .collect();
    out.sort_by_key(|a| (std::cmp::Reverse(a.size), a.name.to_lowercase()));
    out
}

/// Windows doesn't care about capitals, and these entries often have others than the folder.
fn find(tree: &Tree, path: &str) -> Option<u32> {
    let root = tree.path(0).to_lowercase();
    let rest = path.to_lowercase();
    let rest = rest.strip_prefix(root.trim_end_matches('\\'))?;
    if !rest.is_empty() && !rest.starts_with('\\') {
        return None;
    }
    rest.split('\\').filter(|p| !p.is_empty()).try_fold(0, |at, part| tree.children(at).find(|&c| tree.name(c).to_lowercase() == part))
}

/// Splits the line that starts an uninstaller into the program and what comes after it.
/// Many are written without quotes, also when there are spaces in the path.
fn split(line: &str, exists: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, after) = rest.split_once('"')?;
        return Some((program.into(), after.trim().into()));
    }
    let lower = line.to_ascii_lowercase();
    let ends = lower.match_indices(".exe").map(|(i, e)| i + e.len()).filter(|&i| line[i..].is_empty() || line[i..].starts_with(' '));
    let mut first = None;
    for end in ends {
        first = first.or(Some(end));
        if exists(&line[..end]) {
            first = Some(end);
            break;
        }
    }
    let end = first?;
    Some((line[..end].into(), line[end..].trim().into()))
}

/// Starts the uninstaller of a program. It asks its own questions and does the work itself.
pub fn uninstall(key: &str) -> Result<(), String> {
    let gone = || "That program is already gone.".to_string();
    let (letter, name) = key.split_at_checked(1).ok_or_else(gone)?;
    let (_, root, place) = PLACES.into_iter().find(|p| p.0 == letter && !name.contains('\\')).ok_or_else(gone)?;
    let line = text(root, &format!(r"{place}\{name}"), "UninstallString").ok_or_else(gone)?;
    let (program, mut rest) = split(&line, |p| Path::new(p).is_file()).ok_or("Its uninstaller can't be started from here.")?;
    let installer = Path::new(&program).file_stem().is_some_and(|s| s.eq_ignore_ascii_case("msiexec"));
    if installer {
        // Many entries say "change" (/I) where they mean "remove"
        let at = rest.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("/i"));
        if at {
            rest.replace_range(..2, "/X");
        }
    } else if program.contains('\\') && !Path::new(&program).is_file() {
        return Err("Its uninstaller is missing.".into());
    }
    // An entry of just this person can be written by any program they run, so it never
    // gets the administrator rights Blackdisk may have
    system::open(&program, &rest, root == Root::Everyone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstallers_are_found_in_every_way_of_writing() {
        let real = |p: &str| [r"C:\Program Files\A B\un.exe", r"C:\x.exe files\un.exe"].contains(&p);
        let s = |line: &str| split(line, real);
        let is = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(s(r#""C:\Program Files\A B\un.exe" /all"#), is(r"C:\Program Files\A B\un.exe", "/all"));
        assert_eq!(s(r"C:\Program Files\A B\un.exe uninstall now"), is(r"C:\Program Files\A B\un.exe", "uninstall now"));
        assert_eq!(s(r"C:\x.exe files\un.exe /S"), is(r"C:\x.exe files\un.exe", "/S"));
        assert_eq!(s("MsiExec.exe /I{12-34}"), is("MsiExec.exe", "/I{12-34}"));
        assert_eq!(s(r#""C:\Steam\steam.exe" steam://uninstall/1"#), is(r"C:\Steam\steam.exe", "steam://uninstall/1"));
        assert_eq!(s("rundll32 something"), None);
        assert_eq!(s(r#""broken"#), None);
        assert_eq!(s(""), None);
    }

    #[test]
    fn shared_folders_are_nobodys_own() {
        for shared in ["", r"C:\", r"C:\Windows", r"C:\Program Files", r"C:\Games", r"C:\Program Files\Common Files\", r"C:\Windows\System32\x", "relative"] {
            assert_eq!(own_folder(shared), None, "{shared}");
        }
        assert_eq!(own_folder(r#""C:\Program Files\Blackdisk""#), Some(r"C:\Program Files\Blackdisk".into()));
        assert_eq!(own_folder("D:/Games/One/"), Some(r"D:\Games\One".into()));
    }

    #[test]
    fn the_list_of_this_pc_can_be_read() {
        let all = list(None);
        println!("{} programs, {} with a size", all.len(), all.iter().filter(|a| a.size.is_some()).count());
        assert!(!all.is_empty() && all.iter().all(|a| !a.name.is_empty() && a.id.is_none()));
        assert!(uninstall("").is_err() && uninstall(r"cx\..\y").is_err() && uninstall("znothing").is_err() && uninstall("cnot here at all").is_err());
    }
}
