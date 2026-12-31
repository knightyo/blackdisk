#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod apps;
#[cfg_attr(unix, path = "trash.rs")]
mod bin;
mod find;
#[cfg(target_os = "linux")]
mod helper;
mod history;
#[cfg(windows)]
mod menu;
mod mine;
mod protect;
#[cfg(windows)]
mod registry;
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "unix.rs")]
mod system;
#[cfg(windows)]
mod watch;

use history::History;
use protect::is_protected;
use scanner::{Progress, SEP, Search, Snapshot, Tree, Twin};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

type Reply<T> = Result<T, String>;

struct Undo {
    removed: scanner::Removed,
    path: String,
    landed: String,
}

struct Session {
    tree: Tree,
    /// Size of the whole drive, or 0 for a folder
    capacity: u64,
    undo: Vec<Undo>,
    /// Earlier scans of the same place, and when this one was
    history: Option<History>,
    time: u64,
    /// Files with the same content, once someone looked for them
    copies: Option<Vec<Vec<Twin>>>,
    /// Sizes that are known better than from the scan
    measured: HashMap<u32, u64>,
}

impl Session {
    fn size(&self, id: u32) -> u64 {
        self.measured.get(&id).copied().unwrap_or_else(|| self.tree.size(id))
    }
}

#[derive(Default)]
struct App {
    session: Mutex<Option<Session>>,
    progress: Mutex<Arc<Progress>>,
    search: Mutex<Arc<Search>>,
    /// Programs whose uninstaller was started, also from before the last scan
    #[cfg(windows)]
    leaving: Mutex<Vec<apps::Leaving>>,
    /// A newer version that was found
    update: Mutex<Option<Update>>,
}

impl App {
    fn session(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn read<T>(&self, f: impl FnOnce(&Session) -> T) -> Reply<T> {
        self.session().as_ref().map(f).ok_or_else(|| "Nothing has been scanned yet.".into())
    }
}

#[derive(Serialize)]
struct Drive {
    root: String,
    label: String,
    total: u64,
    free: u64,
}

#[derive(Serialize)]
struct Item {
    id: u32,
    name: String,
    size: u64,
    files: u32,
    dir: bool,
    locked: bool,
    path: String,
}

#[derive(Serialize)]
struct Slice {
    id: u32,
    name: String,
    size: u64,
    files: u32,
    dir: bool,
    locked: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kids: Vec<Slice>,
    /// Entries too small to draw: how many, and their size together
    rest: (u32, u64),
}

#[derive(Serialize)]
struct View {
    slice: Slice,
    path: String,
    trail: Vec<(u32, String)>,
    list: Vec<Item>,
    more: usize,
    easy: Vec<Item>,
    capacity: u64,
    unreadable: u32,
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    item: Item,
    by: u64,
    spread: bool,
}

#[derive(Serialize)]
struct Growth {
    /// When the earlier scans were, newest first, and the one compared with
    times: Vec<u64>,
    since: Option<u64>,
    before: u64,
    now: u64,
    rows: Vec<Row>,
}

#[derive(Serialize)]
struct Kind {
    kind: usize,
    size: u64,
    files: u32,
}

#[derive(Serialize)]
struct Outcome {
    freed: u64,
    done: Vec<u32>,
    /// Name and reason
    failed: Vec<(String, String)>,
}

fn item(tree: &Tree, id: u32) -> Item {
    let path = tree.path(id);
    Item { id, name: tree.name(id).into(), size: tree.size(id), files: tree.files(id), dir: tree.is_dir(id), locked: is_protected(&path), path }
}

const RINGS: u32 = 6;
/// Share of the circle below which a slice is too thin to draw
const THIN: f64 = 0.0026;

fn slice(tree: &Tree, id: u32, path: &str, whole: u64, depth: u32) -> Slice {
    let mut s = Slice { id, name: tree.name(id).into(), size: tree.size(id), files: tree.files(id), dir: tree.is_dir(id), locked: is_protected(path), kids: Vec::new(), rest: (0, 0) };
    if depth == RINGS {
        return s;
    }
    for c in tree.largest_children(id) {
        if (tree.size(c) as f64) < whole as f64 * THIN {
            s.rest.0 += 1;
            s.rest.1 += tree.size(c);
        } else {
            let sub = format!("{}{SEP}{}", path.trim_end_matches(SEP), tree.name(c));
            s.kids.push(slice(tree, c, &sub, whole, depth + 1));
        }
    }
    s
}

/// Last entry is everything that fits nowhere else. Same order as KINDS in the UI.
const KINDS: [&[&str]; 7] = [
    &["ucas", "utoc", "pak", "vpk", "wad", "bsa", "ba2", "assets", "bundle", "uasset", "umap", "forge", "rpf", "xp3", "ress", "starpak", "rpak"],
    &["mp4", "mkv", "mov", "webm", "avi", "wmv", "m4v", "flv"],
    &["jpg", "jpeg", "png", "raw", "webp", "gif", "svg", "heic", "psd", "bmp", "tif", "tiff", "dds", "exr", "cr2", "nef", "arw", "avif"],
    &["exe", "dll", "msi", "sys", "so", "dylib", "msix", "appx", "node", "jar", "apk", "ocx"],
    &["zip", "7z", "iso", "rar", "gz", "tar", "xz", "zst", "bz2", "cab", "vhdx", "vhd", "vmdk", "img", "wim", "esd"],
    &["rlib", "rmeta", "pdb", "lib", "obj", "o", "a", "js", "mjs", "ts", "tsx", "jsx", "rs", "py", "pyc", "html", "css", "json", "map", "c", "h", "cpp", "hpp", "cs", "java", "class", "go", "ilk"],
    &["wav", "mp3", "flac", "m4a", "ogg", "opus", "aac", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "txt", "md", "epub"],
];

/// Folders that game launchers install into.
fn is_game_library(folder: &str) -> bool {
    ["steamapps", "EA Games", "Epic Games", "XboxGames", "Riot Games", "GOG Games", "Ubisoft Game Launcher"].iter().any(|g| g.eq_ignore_ascii_case(folder))
}

/// Many games keep their data in files with made-up extensions, or none.
fn kind_in(name: &str, in_game: bool) -> usize {
    match kind_of(name) {
        k if k == KINDS.len() && in_game => 0,
        k => k,
    }
}

fn kind_of(name: &str) -> usize {
    let Some((stem, ext)) = name.rsplit_once('.') else { return KINDS.len() };
    if stem.is_empty() || ext.len() > 8 {
        return KINDS.len();
    }
    KINDS.iter().position(|k| k.iter().any(|e| e.eq_ignore_ascii_case(ext))).unwrap_or(KINDS.len())
}

#[tauri::command(async)]
fn drives() -> Vec<Drive> {
    system::drives()
}

#[cfg(target_os = "linux")]
#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    use gtk::prelude::*;
    let (tell, mut told) = tauri::async_runtime::channel(1);
    let app = window.clone();
    // GTK only works on the thread that draws the window
    window
        .run_on_main_thread(move || {
            let dialog = gtk::FileChooserNative::new(Some("Choose a folder"), app.gtk_window().ok().as_ref(), gtk::FileChooserAction::SelectFolder, Some("Choose"), Some("Cancel"));
            // It closes when nobody holds on to it, so it holds on to itself until then
            let open = std::cell::RefCell::new(Some(dialog.clone()));
            dialog.connect_response(move |dialog, answer| {
                let path = (answer == gtk::ResponseType::Accept).then(|| dialog.filename()).flatten();
                let _ = tell.try_send(path.map(|p| p.to_string_lossy().into_owned()));
                open.take();
            });
            dialog.show();
        })
        .ok()?;
    told.recv().await.flatten()
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    // Belongs to the app window, so it can't end up behind it
    rfd::AsyncFileDialog::new().set_parent(&window).pick_folder().await.map(|f| f.path().to_string_lossy().into_owned())
}

fn read(root: &str, progress: &Progress) -> Option<Tree> {
    #[cfg(target_os = "linux")]
    if let Some(tree) = helper::scan(root, progress) {
        return Some(tree);
    }
    scanner::scan(root, progress)
}

/// Resolves to false when the scan was cancelled.
#[tauri::command]
async fn scan(_window: tauri::Window, app: State<'_, App>, root: String, progress: Channel<(u64, u64)>) -> Reply<bool> {
    let state = Arc::new(Progress::default());
    {
        let mut current = app.progress.lock().unwrap_or_else(|e| e.into_inner());
        current.cancel.store(true, Relaxed);
        *current = state.clone();
    }
    find::cancel_copies(app.clone());
    // The old tree goes first, so two never sit in memory together
    *app.session() = None;
    let folder = root.clone();
    let job = tauri::async_runtime::spawn_blocking(move || {
        let shared = state.clone();
        let scan = std::thread::spawn(move || read(&folder, &shared));
        let mut told = std::time::Instant::now();
        while !scan.is_finished() {
            // The readers may still be waiting for the disk; they stop by themselves
            if state.cancel.load(Relaxed) {
                return None;
            }
            if told.elapsed() > Duration::from_millis(80) {
                told = std::time::Instant::now();
                let _ = progress.send((state.files.load(Relaxed), state.bytes.load(Relaxed)));
            }
            // Short, because a fast scan is over in no time
            std::thread::sleep(Duration::from_millis(5));
        }
        let tree = scan.join().ok().flatten()?;
        let snapshot = Snapshot::take(&tree);
        Some((tree, snapshot))
    });
    let Some((tree, snapshot)) = job.await.map_err(|e| e.to_string())? else { return Ok(false) };
    if tree.is_empty() {
        return Err(if tree.unreadable > 0 { "That folder can't be opened.".into() } else { "That folder is empty.".into() });
    }
    let capacity = if system::is_drive(&root) { system::space(&root).map_or(0, |s| s.0) } else { 0 };
    let time = history::now();
    let history = History::of(&root, tree.fast);
    // Nobody has to wait for the disk
    if let Some(history) = history.clone() {
        std::thread::spawn(move || history.save(time, &snapshot));
    }
    *app.session() = Some(Session { tree, capacity, undo: Vec::new(), history, time, copies: None, measured: HashMap::new() });
    #[cfg(windows)]
    system::check_memory(&_window, false);
    Ok(true)
}

#[tauri::command]
fn cancel_scan(app: State<App>) {
    app.progress.lock().unwrap_or_else(|e| e.into_inner()).cancel.store(true, Relaxed);
}

#[tauri::command(async)]
fn view(app: State<App>, id: u32) -> Reply<View> {
    app.read(|s| {
        let t = &s.tree;
        let id = if t.contains(id) && t.is_dir(id) { id } else { 0 };
        let all = t.largest_children(id);
        View {
            slice: slice(t, id, &t.path(id), t.size(id).max(1), 0),
            path: t.path(id),
            trail: t.trail(id).into_iter().map(|n| (n, t.name(n).to_string())).collect(),
            list: all.iter().take(120).map(|&c| item(t, c)).collect(),
            more: all.len().saturating_sub(120),
            easy: t.rebuildable(id).into_iter().map(|e| item(t, e)).collect(),
            capacity: s.capacity,
            unreadable: t.unreadable,
        }
    })
}

/// The largest things in a folder, and how many smaller ones there are.
#[tauri::command(async)]
fn children(app: State<App>, id: u32) -> Reply<(Vec<Item>, usize)> {
    app.read(|s| {
        let all = if s.tree.contains(id) { s.tree.largest_children(id) } else { Vec::new() };
        (all.iter().take(150).map(|&c| item(&s.tree, c)).collect(), all.len().saturating_sub(150))
    })
}

#[tauri::command(async)]
fn largest_files(app: State<App>, query: String, kind: Option<usize>) -> Reply<Vec<Item>> {
    let query = query.trim().to_lowercase();
    app.read(|s| {
        let t = &s.tree;
        let keep = |name: &str, in_game: bool| kind.is_none_or(|k| kind_in(name, in_game) == k) && (query.is_empty() || name.to_lowercase().contains(&query));
        t.largest_files(150, is_game_library, keep).into_iter().map(|id| item(t, id)).collect()
    })
}

#[tauri::command(async)]
fn kinds(app: State<App>) -> Reply<Vec<Kind>> {
    app.read(|s| {
        let mut all: Vec<Kind> = (0..=KINDS.len()).map(|kind| Kind { kind, size: 0, files: 0 }).collect();
        s.tree.each_file(is_game_library, |id, in_game| {
            let k = &mut all[kind_in(s.tree.name(id), in_game)];
            k.size += s.tree.size(id);
            k.files += 1;
        });
        all.retain(|k| k.files > 0);
        all.sort_by_key(|k| std::cmp::Reverse(k.size));
        all
    })
}

/// What takes up more space than in an earlier scan.
#[tauri::command(async)]
fn growth(app: State<App>, since: Option<u64>) -> Reply<Growth> {
    app.read(|s| {
        let mut times = s.history.as_ref().map_or_else(Vec::new, History::times);
        times.retain(|&t| t < s.time);
        let since = since.filter(|t| times.contains(t)).or_else(|| history::usual(&times, s.time));
        let old = since.and_then(|t| s.history.as_ref()?.load(t));
        let rows = old.as_ref().map_or_else(Vec::new, |old| old.grown(&s.tree));
        Growth {
            times,
            since: since.filter(|_| old.is_some()),
            before: old.map_or(0, |o| o.total()),
            now: s.tree.size(0),
            rows: rows.into_iter().take(150).map(|g| Row { item: item(&s.tree, g.id), by: g.by, spread: g.spread }).collect(),
        }
    })
}

/// Why something may not be deleted. The UI hides these too, but this is what counts.
fn refusal(id: u32, path: &str, size: u64, room: u64) -> Option<&'static str> {
    if id == 0 {
        Some("is the folder that was scanned and stays")
    } else if is_protected(path) {
        Some(if cfg!(windows) { "belongs to Windows and stays" } else { "belongs to the system and stays" })
    } else if size > room {
        Some("doesn't fit in the Recycle Bin")
    } else {
        None
    }
}

#[tauri::command(async)]
fn recycle(app: State<App>, ids: Vec<u32>) -> Reply<Outcome> {
    let mut guard = app.session();
    let s = guard.as_mut().ok_or("Nothing has been scanned yet.")?;
    let mut out = Outcome { freed: 0, done: Vec::new(), failed: Vec::new() };
    let mut go = Vec::new();
    let mut room = None;
    for id in ids {
        if !s.tree.contains(id) || go.iter().any(|&(g, _)| g == id) {
            continue;
        }
        let path = s.tree.path(id);
        let room = room.get_or_insert_with(|| bin::capacity(&path).unwrap_or(u64::MAX));
        match refusal(id, &path, s.size(id), *room) {
            Some(why) => out.failed.push((s.tree.name(id).into(), why.into())),
            None => {
                *room -= s.size(id);
                go.push((id, path));
            }
        }
    }
    // This can take a while, and the other screens still want to read the tree.
    // The UI starts no scan in the meantime.
    drop(guard);
    let results = bin::recycle(go.iter().map(|g| g.1.clone()).collect());
    let mut guard = app.session();
    let s = guard.as_mut().ok_or("Nothing has been scanned yet.")?;
    let mut undo = Vec::new();
    for ((id, path), result) in go.into_iter().zip(results) {
        match result {
            Ok(landed) => {
                out.freed += s.size(id);
                out.done.push(id);
                undo.push(Undo { removed: s.tree.remove(id), path, landed });
            }
            Err(why) => out.failed.push((s.tree.name(id).into(), why.into())),
        }
    }
    if !undo.is_empty() {
        s.undo = undo;
    }
    Ok(out)
}

/// Brings back what the last delete took. Returns what could not be restored.
#[tauri::command(async)]
fn undo(app: State<App>) -> Reply<Vec<(String, String)>> {
    let mut guard = app.session();
    let s = guard.as_mut().ok_or("Nothing has been scanned yet.")?;
    let mut failed = Vec::new();
    for u in std::mem::take(&mut s.undo).into_iter().rev() {
        match bin::put_back(&u.landed, &u.path) {
            Ok(()) => s.tree.restore(&u.removed),
            Err(why) => failed.push((s.tree.name(u.removed.id).into(), why.into())),
        }
    }
    Ok(failed)
}

/// How many things are in the Recycle Bin, their size, and whether we may not look inside.
#[tauri::command(async)]
fn bin_content() -> (u64, u64, bool) {
    let (items, bytes) = bin::content();
    (items, bytes, bin::is_closed())
}

/// Shows the Trash in Finder, for when only Finder may look inside.
#[tauri::command(async)]
fn open_bin() {
    #[cfg(target_os = "macos")]
    if let Some(home) = system::home() {
        let _ = std::process::Command::new("open").arg(home.join(".Trash")).status();
    }
}

/// Deletes what is in the Recycle Bin for good. Returns the bytes freed.
#[tauri::command(async)]
fn empty_bin(app: State<App>) -> Reply<u64> {
    let freed = bin::empty()?;
    if let Some(s) = app.session().as_mut() {
        s.undo.clear();
        let bins = bin::places(&s.tree);
        forget_emptied(&mut s.tree, bins);
    }
    Ok(freed)
}

/// Takes what is no longer in these folders of the Recycle Bin out of a scanned drive.
fn forget_emptied(tree: &mut Tree, bins: Vec<u32>) {
    let inside: Vec<u32> = bins.into_iter().flat_map(|b| tree.children(b)).collect();
    for id in inside {
        if std::fs::symlink_metadata(tree.path(id)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            tree.remove(id);
        }
    }
}

#[cfg(windows)]
#[tauri::command(async)]
fn installed(app: State<App>) -> Vec<apps::Installed> {
    apps::list(app.session().as_ref().map(|s| &s.tree))
}

#[cfg(windows)]
#[derive(Serialize)]
struct Uninstalls {
    /// Programs that are gone since the last look, their folders and how much that freed
    done: Vec<String>,
    gone: Vec<String>,
    freed: u64,
    /// Uninstallers that aren't finished
    waiting: usize,
    /// What the programs that are gone left behind
    left: Vec<Item>,
}

/// Looks whether uninstallers are done, and what they left behind.
#[cfg(windows)]
#[tauri::command(async)]
fn uninstalls(app: State<App>) -> Reply<Uninstalls> {
    let mut guard = app.session();
    let s = guard.as_mut().ok_or("Nothing has been scanned yet.")?;
    let mut leaving = app.leaving.lock().unwrap_or_else(|e| e.into_inner());
    let done: Vec<_> = leaving.extract_if(.., |p| p.is_gone()).collect();
    let mut out = Uninstalls { done: Vec::new(), gone: Vec::new(), freed: 0, waiting: leaving.len(), left: Vec::new() };
    for program in done {
        let left = program.left(&s.tree);
        // It may have grown or shrunk since the scan
        for &id in &left {
            let now = scanner::scan(&s.tree.path(id), &Progress::default()).map_or(0, |t| t.size(0));
            s.measured.insert(id, now);
        }
        if let Some(id) = program.folder(&s.tree) {
            let path = s.tree.path(id);
            if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                out.freed += s.tree.remove(id).size();
                out.gone.push(path);
            } else if left.contains(&id) {
                out.freed += s.tree.size(id).saturating_sub(s.size(id));
            }
        }
        out.left.extend(left.into_iter().map(|id| Item { size: s.size(id), ..item(&s.tree, id) }));
        out.done.push(program.name);
    }
    Ok(out)
}

/// Starts the uninstaller of a program.
#[cfg(windows)]
#[tauri::command(async)]
fn uninstall(app: State<App>, key: String) -> Reply<()> {
    let program = apps::leaving(&key);
    apps::uninstall(&key)?;
    let mut leaving = app.leaving.lock().unwrap_or_else(|e| e.into_inner());
    leaving.retain(|l| !l.is(&key));
    leaving.extend(program);
    Ok(())
}

/// Whether the right-click option and the warning for a full drive are on.
#[cfg(windows)]
#[tauri::command(async)]
fn options() -> (bool, bool) {
    (menu::is_on(), watch::is_on())
}

#[cfg(windows)]
#[tauri::command(async)]
fn set_option(warning: bool, on: bool) -> Reply<()> {
    if warning { watch::turn(on) } else { menu::turn(on) }
}

/// The folder this app was opened with, from a right-click or a warning.
fn start_folder() -> Option<String> {
    let given = std::env::args().skip(1).find(|a| !a.starts_with("--"))?;
    // `"C:\"` arrives as `C:"`, because that `\` belongs to the quote
    let given = given.strip_suffix('"').map_or(given.clone(), |g| format!("{g}{SEP}"));
    let path = std::path::absolute(given).ok()?;
    path.is_dir().then(|| path.to_str().map(String::from)).flatten()
}

#[tauri::command]
fn opened_with() -> Option<String> {
    start_folder()
}

#[tauri::command(async)]
fn reveal(app: State<App>, id: u32) -> Reply<()> {
    let path = app.read(|s| s.tree.contains(id).then(|| s.tree.path(id)))?.ok_or("Not found.")?;
    system::reveal(&path)
}

/// Looks for a newer version. Returns its number, or nothing when this is the newest.
#[tauri::command]
async fn find_update(handle: AppHandle, app: State<'_, App>) -> Reply<Option<String>> {
    let found = handle.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let version = found.as_ref().map(|u| u.version.clone());
    *app.update.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(version)
}

/// Downloads the newer version, checks its signature and starts its installer, which
/// closes this app and opens the new one. Only comes back when something went wrong.
#[tauri::command]
async fn install_update(app: State<'_, App>, progress: Channel<u64>) -> Reply<()> {
    let update = app.update.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("There is no update.")?;
    let (mut got, mut told) = (0, 0);
    let step = move |n: usize, total: Option<u64>| {
        got += n as u64;
        let percent = got * 100 / total.unwrap_or(u64::MAX).max(1);
        if percent != told {
            told = percent;
            let _ = progress.send(percent);
        }
    };
    update.download_and_install(step, || {}).await.map_err(|e| format!("The update didn't work: {e}"))
}

/// Whether scans are as fast as they can be. If not, there is a button for it.
#[tauri::command]
fn is_admin() -> bool {
    #[cfg(target_os = "linux")]
    return !helper::was_refused();
    #[cfg(not(target_os = "linux"))]
    system::is_admin()
}

#[tauri::command(async)]
fn restart_as_admin(handle: AppHandle) {
    if system::ask_for_access() {
        handle.exit(0);
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    helper::take_over();
    #[cfg(windows)]
    if std::env::args().any(|a| a == watch::FLAG) {
        return watch::run();
    }
    if !system::before_window() {
        return;
    }
    #[cfg(windows)]
    std::thread::spawn(|| {
        menu::start();
        watch::start();
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(App::default())
        .on_window_event(|_window, _event| {
            #[cfg(windows)]
            if let tauri::WindowEvent::Focused(focused) = _event {
                system::check_memory(_window, *focused);
            }
        })
        .invoke_handler(tauri::generate_handler![
            drives,
            pick_folder,
            opened_with,
            scan,
            cancel_scan,
            view,
            children,
            largest_files,
            kinds,
            growth,
            find::old_files,
            find::find_copies,
            find::cancel_copies,
            find::copies,
            find::suggestions,
            find::compare_times,
            find::compare,
            #[cfg(windows)]
            installed,
            #[cfg(windows)]
            uninstall,
            #[cfg(windows)]
            uninstalls,
            #[cfg(windows)]
            options,
            #[cfg(windows)]
            set_option,
            recycle,
            undo,
            bin_content,
            open_bin,
            empty_bin,
            reveal,
            find_update,
            install_update,
            is_admin,
            restart_as_admin
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}

#[cfg(test)]
mod tests {
    use super::{kind_of, refusal};

    #[cfg(unix)]
    #[test]
    fn some_things_are_never_deleted() {
        let home = crate::system::home().unwrap();
        let own = home.join("Downloads/big.iso");
        assert!(refusal(0, own.to_str().unwrap(), 1, 9).is_some());
        assert!(refusal(5, "/usr/bin/env", 1, 9).is_some());
        assert!(refusal(5, home.to_str().unwrap(), 1, 9).is_some());
        assert!(refusal(5, own.to_str().unwrap(), 9, 9).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn some_things_are_never_deleted() {
        assert!(refusal(0, r"C:\Users\me\Downloads", 1, 9).is_some());
        assert!(refusal(5, r"C:\Windows\System32", 1, 9).is_some());
        assert!(refusal(5, r"C:\Users\me\big.iso", 10, 9).is_some());
        assert!(refusal(5, r"C:\Users\me\small.iso", 9, 9).is_none());
    }

    #[test]
    fn an_emptied_bin_leaves_the_tree() {
        let root = std::env::temp_dir().join(format!("blackdisk-forget-{}", std::process::id()));
        let mine = root.join("$Recycle.Bin/S-1");
        std::fs::create_dir_all(mine.join("$RA")).unwrap();
        std::fs::write(mine.join("$RA/film.mkv"), vec![1; 90_000]).unwrap();
        std::fs::write(mine.join("$RB.txt"), vec![1; 50_000]).unwrap();
        std::fs::write(root.join("other.txt"), vec![1; 50_000]).unwrap();
        let mut tree = scanner::scan(root.to_str().unwrap(), &Default::default()).unwrap();
        let whole = tree.size(0);
        let bin = tree.find(&format!("{}{1}$Recycle.Bin{1}S-1", tree.path(0), std::path::MAIN_SEPARATOR)).unwrap();
        #[cfg(windows)]
        assert_eq!(crate::bin::places(&tree), [bin]);
        super::forget_emptied(&mut tree, vec![bin]);
        assert_eq!((tree.size(0), tree.files(0)), (whole, 3), "everything is still there");
        std::fs::remove_dir_all(mine.join("$RA")).unwrap();
        super::forget_emptied(&mut tree, vec![bin]);
        assert!(tree.size(0) <= whole - 90_000 && tree.files(0) == 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn kinds_come_from_the_extension() {
        assert_eq!(kind_of("clip.MP4"), 1);
        assert_eq!(kind_of("pakchunk0.ucas"), 0);
        assert_eq!(kind_of(".gitignore"), 7);
        assert_eq!(kind_of("no extension"), 7);
        assert_eq!((super::kind_in("0O", true), super::kind_in("game.exe", true)), (0, 3));
    }
}
