//! Old files, files that are there twice, and what changed between two scans.

use crate::history::{self, History};
use crate::{App, bin, Item, RINGS, Reply, THIN, item, kind_in, mine, system};
use scanner::{Changes, SEP, Search, Twin};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, UNIX_EPOCH};
use tauri::State;
use tauri::ipc::Channel;

/// Smaller old files aren't worth a row
const BIG: u64 = 10 << 20;
/// Copies of smaller files hardly free anything, and there are very many
const WORTH_COMPARING: u64 = 1 << 20;
const MONTH: u64 = 30 * 24 * 3600 + 10 * 3600;

/// Folders of installed programs, in small letters.
fn installed() -> HashSet<String> {
    #[cfg(windows)]
    return crate::apps::folders();
    #[cfg(not(windows))]
    HashSet::new()
}

#[derive(Serialize)]
pub struct Dated {
    #[serde(flatten)]
    item: Item,
    changed: u64,
}

#[derive(Serialize)]
pub struct Old {
    rows: Vec<Dated>,
    /// Of everything found, also what has no row
    files: usize,
    size: u64,
}

/// When something was last changed or put here, whichever was later: a download can
/// bring a date from years ago.
fn touched(path: &str) -> Option<u64> {
    let about = std::fs::symlink_metadata(path).ok()?;
    let seconds = |t: std::io::Result<std::time::SystemTime>| t.ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
    seconds(about.modified()).max(seconds(about.created()))
}

/// Large files of someone's own that didn't change for this many months, largest first,
/// with their dates. The time says which scan they are from.
fn untouched(app: &App, query: &str, kind: Option<usize>, months: u32) -> Reply<(Vec<(u32, u64)>, u64)> {
    let (query, installed) = (query.trim().to_lowercase(), installed());
    let (found, time) = app.read(|s| {
        let mut found = mine::files(&s.tree, BIG, &installed);
        found.retain(|f| {
            let name = s.tree.name(f.0);
            s.tree.exists(f.0) && kind.is_none_or(|k| kind_in(name, false) == k) && (query.is_empty() || name.to_lowercase().contains(&query))
        });
        found.sort_by_key(|f| Reverse(s.tree.size(f.0)));
        (found, s.time)
    })?;
    // The dates come from the disk, and the other screens don't have to wait for that
    let limit = history::now().saturating_sub(months as u64 * MONTH);
    let dates: Vec<u64> = found.iter().map(|f| touched(&f.1).unwrap_or(u64::MAX)).collect();
    Ok((found.iter().map(|f| f.0).zip(dates).filter(|f| f.1 <= limit).collect(), time))
}

#[tauri::command(async)]
pub fn old_files(app: State<App>, query: String, kind: Option<usize>, months: u32) -> Reply<Old> {
    let (mut kept, time) = untouched(&app, &query, kind, months)?;
    app.read(|s| {
        if s.time != time {
            kept.clear();
        }
        Old { files: kept.len(), size: kept.iter().map(|k| s.tree.size(k.0)).sum(), rows: kept.iter().take(150).map(|&(id, changed)| Dated { item: item(&s.tree, id), changed }).collect() }
    })
}

/// What is found so far while files are compared.
#[derive(Serialize, Clone)]
pub struct Step {
    /// 0 until it is known how much there is to compare
    todo: u64,
    read: u64,
    found: u64,
}

#[derive(Serialize)]
pub struct Copies {
    /// Files with the same content. The first is the one most likely to stay.
    groups: Vec<Vec<Dated>>,
    /// How many groups there are, also those without a row
    count: usize,
    /// What it frees to keep one of each
    spare: u64,
}

/// `film (1).mkv` and `film - Copy.mkv` were made from another one.
fn is_named_like_a_copy(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |p| p.0).to_lowercase();
    let numbered = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    numbered || stem.ends_with(" copy") || stem.contains(" - copy") || stem.starts_with("copy of ")
}

/// Smallest for the file that should stay.
fn order(path: &str, name: &str, changed: u64) -> (bool, bool, u64, usize, String) {
    let lower = path.to_lowercase();
    let passing = ["downloads", "temp", "tmp"].iter().any(|f| lower.split(SEP).any(|p| p == *f));
    (is_named_like_a_copy(name), passing, changed, path.len(), lower)
}

/// Looks for files with the same content. False when it was stopped.
#[tauri::command]
pub async fn find_copies(app: State<'_, App>, progress: Channel<Step>) -> Reply<bool> {
    let search = Arc::new(Search::default());
    {
        let mut current = app.search.lock().unwrap_or_else(|e| e.into_inner());
        current.cancel.store(true, Relaxed);
        *current = search.clone();
    }
    let installed = tauri::async_runtime::spawn_blocking(installed).await.map_err(|e| e.to_string())?;
    let (groups, root, time) = app.read(|s| {
        let mut files = mine::files(&s.tree, WORTH_COMPARING, &installed);
        files.retain(|f| s.tree.exists(f.0));
        files.sort_unstable_by_key(|f| s.tree.size(f.0));
        let groups: Vec<_> = files.chunk_by(|a, b| s.tree.size(a.0) == s.tree.size(b.0)).filter(|g| g.len() > 1).map(<[_]>::to_vec).collect();
        (groups, s.tree.path(0), s.time)
    })?;
    let found = tauri::async_runtime::spawn_blocking(move || {
        let shared = search.clone();
        let work = std::thread::spawn(move || scanner::twins(groups, system::readers(&root), &shared));
        while !work.is_finished() {
            let _ = progress.send(Step { todo: search.todo.load(Relaxed), read: search.read.load(Relaxed), found: search.found.load(Relaxed) });
            std::thread::sleep(Duration::from_millis(100));
        }
        work.join().ok().flatten()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(mut found) = found else { return Ok(false) };
    let mut guard = app.session();
    let Some(s) = guard.as_mut().filter(|s| s.time == time) else { return Ok(false) };
    for group in &mut found {
        group.sort_by_cached_key(|t| order(&s.tree.path(t.id), s.tree.name(t.id), t.changed));
    }
    s.copies = Some(found);
    Ok(true)
}

#[tauri::command]
pub fn cancel_copies(app: State<App>) {
    app.search.lock().unwrap_or_else(|e| e.into_inner()).cancel.store(true, Relaxed);
}

/// The copies found last time, without what was deleted since. Nothing before a search.
#[tauri::command(async)]
pub fn copies(app: State<App>) -> Reply<Option<Copies>> {
    app.read(|s| {
        let t = &s.tree;
        let mut groups: Vec<Vec<Twin>> = s.copies.as_ref()?.iter().map(|g| g.iter().filter(|c| t.exists(c.id)).copied().collect()).collect();
        groups.retain(|g: &Vec<Twin>| g.len() > 1);
        let spare = |g: &Vec<Twin>| g[1..].iter().map(|c| t.size(c.id)).sum::<u64>();
        groups.sort_by_key(|g| Reverse(spare(g)));
        let row = |c: &Twin| Dated { item: item(t, c.id), changed: c.changed };
        Some(Copies { count: groups.len(), spare: groups.iter().map(spare).sum(), groups: groups.iter().take(100).map(|g| g.iter().take(50).map(row).collect()).collect() })
    })
}

/// What could go when someone needs space. Every file is in here once.
#[derive(Serialize)]
pub struct Suggestions {
    /// Caches and build files
    easy: Vec<Item>,
    /// Copies of a file that stays
    copies: Vec<Dated>,
    old: Vec<Dated>,
    /// Whether someone looked for copies, otherwise there are none in it
    searched: bool,
    /// Already in the Recycle Bin of this drive
    bin: u64,
}

#[tauri::command(async)]
pub fn suggestions(app: State<App>, months: u32) -> Reply<Suggestions> {
    let (old, time) = untouched(&app, "", None, months)?;
    let bin = bin::bytes_on(&app.read(|s| s.tree.path(0))?);
    app.read(|s| {
        let t = &s.tree;
        let easy: Vec<Item> = t.rebuildable(0).into_iter().map(|id| item(t, id)).filter(|i| !i.locked).take(100).collect();
        let folders: HashSet<u32> = easy.iter().map(|e| e.id).collect();
        let apart = |id: u32| t.exists(id) && !t.trail(id).iter().any(|n| folders.contains(n));
        let groups: Vec<Vec<&Twin>> = s.copies.iter().flatten().map(|g| g.iter().filter(|c| apart(c.id)).collect()).filter(|g: &Vec<_>| g.len() > 1).collect();
        // Also not the one that stays: when it is old, it would be the last to go
        let twins: HashSet<u32> = groups.iter().flatten().map(|c| c.id).collect();
        let mut copies: Vec<&Twin> = groups.iter().flat_map(|g| &g[1..]).copied().collect();
        copies.sort_by_key(|c| Reverse(t.size(c.id)));
        let old = old.iter().filter(|o| s.time == time && !twins.contains(&o.0) && apart(o.0)).take(50).map(|&(id, changed)| Dated { item: item(t, id), changed }).collect();
        Suggestions { easy, copies: copies.iter().take(200).map(|c| Dated { item: item(t, c.id), changed: c.changed }).collect(), old, searched: s.copies.is_some(), bin }
    })
}

/// A slice of two scans together. Its size is the room it gets.
#[derive(Serialize)]
pub struct Shift {
    id: u32,
    name: String,
    size: u64,
    was: u64,
    now: u64,
    dir: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kids: Vec<Shift>,
    rest: (u32, u64),
}

#[derive(Serialize)]
pub struct Compared {
    slice: Shift,
    path: String,
    trail: Vec<(u32, String)>,
    /// What changed most in this folder comes first
    list: Vec<Shift>,
    /// How many things in it stayed the same
    same: usize,
}

fn shift(c: &Changes, id: u32) -> Shift {
    let one = &c[id];
    Shift { id, name: one.name.clone(), size: one.weight, was: one.was, now: one.now, dir: one.dir, kids: Vec::new(), rest: (0, 0) }
}

fn shifts(c: &Changes, id: u32, whole: u64, depth: u32) -> Shift {
    let mut s = shift(c, id);
    if depth == RINGS {
        return s;
    }
    let mut inside: Vec<u32> = c.inside(id).collect();
    if s.dir {
        s.rest.1 = c.small(id);
    }
    inside.sort_by_key(|&i| Reverse(c[i].weight));
    for i in inside {
        if (c[i].weight as f64) < whole as f64 * THIN {
            s.rest.0 += 1;
            s.rest.1 += c[i].weight;
        } else {
            s.kids.push(shifts(c, i, whole, depth + 1));
        }
    }
    s
}

/// Scans that can be compared with each other, newest first.
#[tauri::command(async)]
pub fn compare_times(app: State<App>) -> Reply<Vec<u64>> {
    let history = app.read(|s| s.history.clone())?;
    Ok(history.map_or_else(Vec::new, |h: History| h.times().into_iter().filter(|&t| h.has_names(t)).collect()))
}

/// A folder as it was in two scans. `id` only means something for the same two.
#[tauri::command(async)]
pub fn compare(app: State<App>, from: u64, to: u64, id: u32) -> Reply<Compared> {
    let (history, root) = app.read(|s| (s.history.clone(), s.tree.path(0)))?;
    let load = |time| history.as_ref().and_then(|h: &History| h.load(time)).ok_or("That scan can't be read anymore.");
    let changes = Changes::between(&load(from)?, &load(to)?);
    Ok(compared(&changes, id, &root))
}

fn compared(c: &Changes, id: u32, root: &str) -> Compared {
    let id = if c.contains(id) && c[id].dir { id } else { 0 };
    let trail = c.trail(id);
    let path = trail[1..].iter().fold(root.to_string(), |p, &n| format!("{}{SEP}{}", p.trim_end_matches(SEP), c[n].name));
    let by = |i: &u32| c[*i].was.abs_diff(c[*i].now);
    // Saved sizes are rounded a little, so not every difference is one
    let mut list: Vec<u32> = c.inside(id).filter(|i| by(i) >= 1 << 20).collect();
    let same = c.inside(id).len() - list.len();
    list.sort_by_key(|i| Reverse(by(i)));
    Compared { slice: shifts(c, id, c[id].weight.max(1), 0), path, trail: trail.iter().map(|&n| (n, c[n].name.clone())).collect(), list: list.iter().take(120).map(|&i| shift(c, i)).collect(), same }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner::Snapshot;

    #[test]
    fn the_original_stays() {
        assert!(["a (1).mkv", "a - Copy.txt", "a - Copy (2).txt", "photo copy.jpg", "Copy of x.doc", "b (12)"].iter().all(|n| is_named_like_a_copy(n)));
        assert!(["a.mkv", "Alien (1979 cut).mkv", "copyright.txt", "a ().txt", "(1).txt"].iter().all(|n| !is_named_like_a_copy(n)));
        let p = |parts: &[&str]| parts.join(std::path::MAIN_SEPARATOR_STR);
        let mut all = [(p(&["C:", "me", "Downloads", "film.mkv"]), 5), (p(&["C:", "me", "Videos", "film (1).mkv"]), 1), (p(&["C:", "me", "Videos", "film.mkv"]), 9), (p(&["C:", "me", "Videos", "b", "film.mkv"]), 3)];
        all.sort_by_cached_key(|(path, changed)| order(path, path.rsplit(std::path::MAIN_SEPARATOR).next().unwrap(), *changed));
        assert_eq!(all.map(|a| a.1), [3, 9, 5, 1]);
    }

    #[test]
    fn what_just_arrived_is_not_old() {
        let path = std::env::temp_dir().join(format!("blackdisk-touched-{}", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        // A date from long ago, like one that came with a download
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        let touched = touched(path.to_str().unwrap()).unwrap();
        // Not every Linux drive remembers when a file was made there
        assert!(touched + 60 > history::now() || !cfg!(windows));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_folder_of_two_scans_is_ready_to_draw() {
        let root = std::env::temp_dir().join(format!("blackdisk-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |name: &str, mb: usize| {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            std::fs::write(root.join(name), vec![1; mb << 20]).unwrap();
        };
        let take = || Snapshot::take(&scanner::scan(root.to_str().unwrap(), &Default::default()).unwrap());
        write("a/gone.bin", 6);
        write("a/same.bin", 3);
        write("b.bin", 2);
        let before = take();
        std::fs::remove_file(root.join("a/gone.bin")).unwrap();
        write("a/new/x.bin", 4);
        write("b.bin", 5);
        let after = take();
        let c = Changes::between(&before, &after);
        let top = compared(&c, 0, "C:");
        assert_eq!((top.slice.size >> 20, top.slice.was >> 20, top.slice.now >> 20), (18, 11, 12));
        assert_eq!(top.list.iter().map(|s| (&*s.name, s.was >> 20, s.now >> 20)).collect::<Vec<_>>(), [("b.bin", 2, 5), ("a", 9, 7)]);
        let a = compared(&c, top.list[1].id, "C:");
        assert_eq!(a.path, format!("C:{SEP}a"));
        assert_eq!((a.trail.len(), a.same), (2, 1));
        assert_eq!(a.list.iter().map(|s| (&*s.name, s.was >> 20, s.now >> 20)).collect::<Vec<_>>(), [("gone.bin", 6, 0), ("new", 0, 4)]);
        assert_eq!(compared(&c, 9999, "C:").trail.len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
