//! The programs and games Windows knows, how big they are, and their own uninstallers.

use crate::protect::is_protected;
use crate::registry::{Root, keys, number, text};
use crate::system;
use scanner::Tree;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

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

/// A program whose uninstaller was started.
pub struct Leaving {
    key: String,
    pub name: String,
    by: String,
    folder: Option<String>,
    /// Since when it is off the list. The uninstaller may still be clearing up then.
    off: Option<Instant>,
}

/// How long a program is off the list before what is left counts as left behind.
const SETTLED: Duration = Duration::from_secs(4);

/// Remembers a program before its uninstaller starts, because afterwards nothing says
/// where it was.
pub fn leaving(key: &str) -> Option<Leaving> {
    let e = entries().into_iter().find(|e| e.key == key)?;
    Some(Leaving { key: e.key, name: e.name, by: e.by, folder: e.folder, off: None })
}

impl Leaving {
    pub fn is(&self, key: &str) -> bool {
        self.key == key
    }

    /// Whether its uninstaller is done.
    pub fn is_gone(&mut self) -> bool {
        let there = self.key.split_at_checked(1).is_some_and(|(letter, name)| PLACES.iter().any(|p| p.0 == letter && text(p.1, &format!(r"{}\{name}", p.2), "DisplayName").is_some()));
        if there {
            self.off = None;
            return false;
        }
        self.off.get_or_insert_with(Instant::now).elapsed() >= SETTLED
    }

    /// Its folder in the scan.
    pub fn folder(&self, tree: &Tree) -> Option<u32> {
        find(tree, self.folder.as_ref()?)
    }

    /// What it left behind.
    pub fn left(&self, tree: &Tree) -> Vec<u32> {
        let places = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"].iter().filter_map(|v| std::env::var(v).ok());
        let more = [("LOCALAPPDATA", r"\Programs"), ("USERPROFILE", r"\AppData\LocalLow")].iter().filter_map(|(v, rest)| Some(std::env::var(v).ok()? + rest));
        let places: Vec<String> = places.chain(more).collect();
        leftovers(tree, self, &places, &entries())
    }
}

/// These say nothing about which program a folder belongs to.
const VAGUE: &[&str] = &[
    "app", "application", "apps", "bin", "cache", "client", "common", "data", "default", "desktop", "driver", "drivers", "game", "games", "google", "install", "installer", "java", "launcher", "local", "microsoft", "package",
    "packages", "program", "programs", "service", "setup", "shared", "software", "system", "temp", "tools", "update", "updater", "user", "users", "win32", "win64", "windows", "x64", "x86",
];

/// A name without versions, spaces and signs: `7-Zip 24.08 (x64)` becomes `7zip`.
fn plain(name: &str) -> String {
    let mut depth = 0;
    let outside: String = name
        .chars()
        .filter(|c| {
            depth += (*c == '(') as i32;
            let keep = depth == 0;
            depth -= (*c == ')' && depth > 0) as i32;
            keep
        })
        .collect();
    let is_version = |w: &str| {
        let w = w.trim_start_matches(['v', 'V']);
        (w.contains('.') && w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || c == '.')) || ["version", "x64", "x86", "64-bit", "32-bit"].iter().any(|v| v.eq_ignore_ascii_case(w))
    };
    outside.split_whitespace().filter(|w| !is_version(w)).flat_map(str::chars).filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// `Epic Games, Inc.` becomes `epicgames`.
fn maker(name: &str) -> String {
    let words = name.split([' ', ',', '.']).filter(|w| !["inc", "llc", "ltd", "gmbh", "corp", "corporation", "co", "limited", "bv", "ab", "sa"].contains(&&*w.to_lowercase()));
    plain(&words.collect::<Vec<_>>().join(" "))
}

/// Folders with exactly the name of a program that is gone, in the places where programs
/// keep their things, and its own folder when that is still there. Never one that another
/// program has something to do with.
fn leftovers(tree: &Tree, who: &Leaving, places: &[String], others: &[Entry]) -> Vec<u32> {
    let clear = |n: &String| n.chars().count() > 2 && !VAGUE.contains(&n.as_str());
    let by = maker(&who.by);
    let mut names: Vec<String> = [Some(plain(&who.name)), who.folder.as_ref().and_then(|f| f.rsplit('\\').next()).map(plain)].into_iter().flatten().filter(clear).collect();
    names.retain(|n| !others.iter().any(|o| plain(&o.name) == *n));
    // Next to other things of the same maker `Mozilla Firefox` is just called `Firefox`
    let short: Vec<String> = names.iter().filter_map(|n| n.strip_prefix(&by)).map(String::from).filter(|n| !by.is_empty() && clear(n)).collect();
    let folders = |id: u32| tree.children(id).filter(|&c| tree.is_dir(c));
    let mut found: Vec<u32> = who.folder(tree).into_iter().collect();
    for place in places.iter().filter_map(|p| find(tree, p)) {
        for c in folders(place) {
            let name = plain(tree.name(c));
            if names.contains(&name) {
                found.push(c);
            } else if !by.is_empty() && name == by {
                found.extend(folders(c).filter(|&c| [&names, &short].iter().any(|n| n.contains(&plain(tree.name(c))))));
            }
        }
    }
    let within = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|r| r.starts_with('\\'));
    let taken: Vec<String> = others.iter().filter_map(|o| o.folder.as_ref()).map(|f| f.to_lowercase()).collect();
    let mut kept: Vec<(String, u32)> = Vec::new();
    found.sort_by_key(|&id| tree.path(id).len());
    for id in found {
        let path = tree.path(id);
        let lower = path.to_lowercase();
        let free = !is_protected(&path) && !taken.iter().any(|t| within(t, &lower) || within(&lower, t)) && !kept.iter().any(|k| within(&lower, &k.0));
        // A link would lead somewhere else
        if free && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            kept.push((lower, id));
        }
    }
    kept.into_iter().map(|k| k.1).collect()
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
    fn names_are_compared_without_versions() {
        for (name, is) in [("7-Zip 24.08 (x64)", "7zip"), ("Mozilla Firefox (x64 en-US)", "mozillafirefox"), ("Left 4 Dead 2", "left4dead2"), ("Rocket League®", "rocketleague"), ("OBS Studio v30.1.2", "obsstudio"), ("NBA 2K27", "nba2k27")] {
            assert_eq!(plain(name), is);
        }
        assert_eq!(maker("Epic Games, Inc."), "epicgames");
    }

    #[test]
    fn only_what_a_program_left_is_found() {
        let root = std::env::temp_dir().join(format!("blackdisk-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let base = root.to_str().unwrap().to_string();
        for f in [r"Roaming\Fire Fox\a", r"Roaming\Mozilla\FireFox\b", r"Roaming\Mozilla\Mail\c", r"Local\mozillafirefox\d", r"Local\FirefoxOther\e", r"Local\Firefox\f", r"Programs\Mozilla Firefox\g", r"Programs\Mozilla Firefox\sub\Mozilla Firefox\h", r"Local\Temp\i", r"Data\Player\j"] {
            let path = root.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![1; 9000]).unwrap();
        }
        let tree = scanner::scan(&base, &Default::default()).unwrap();
        let places = ["Roaming", "Local", "Data", "Programs"].map(|p| format!(r"{base}\{p}"));
        let who = |name: &str, by: &str, folder: Option<&str>| Leaving { key: "c".into(), name: name.into(), by: by.into(), folder: folder.map(|f| format!(r"{base}\{f}")), off: None };
        let other = |name: &str, folder: &str| Entry { key: String::new(), name: name.into(), by: String::new(), told: None, folder: Some(format!(r"{base}\{folder}")) };
        let left = |who: &Leaving, others: &[Entry]| {
            let mut all: Vec<String> = leftovers(&tree, who, &places, others).into_iter().map(|id| tree.path(id)[base.len() + 1..].to_string()).collect();
            all.sort();
            all
        };
        let fox = who("Mozilla Firefox 128.0 (x64)", "Mozilla", Some(r"Programs\Mozilla Firefox"));
        let all = [r"Local\mozillafirefox", r"Programs\Mozilla Firefox", r"Roaming\Mozilla\FireFox"];
        assert_eq!(left(&fox, &[]), all);
        assert_eq!(left(&fox, &[other("Mail", r"Roaming\Mozilla\Mail")]), all);
        // Another program is inside, or has the same name
        assert_eq!(left(&fox, &[other("Plugin", r"Programs\Mozilla Firefox\sub")]), all.iter().copied().filter(|a| !a.starts_with("Programs")).collect::<Vec<_>>());
        assert_eq!(left(&fox, &[other("Mozilla Firefox 115.0 (x86)", "elsewhere")]), [r"Programs\Mozilla Firefox"]);
        assert_eq!(left(&who("Temp", "", None), &[]), [""; 0]);
        assert_eq!(left(&who("Media", "Player", None), &[]), [""; 0], "the folder of the maker stays");
        std::fs::remove_dir_all(root).unwrap();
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
