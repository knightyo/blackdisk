#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bin;
mod history;
mod protect;

use history::History;
use protect::is_protected;
use scanner::{Progress, Snapshot, Tree};
use serde::Serialize;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType, TokenElevationTypeLimited};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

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
}

#[derive(Default)]
struct App {
    session: Mutex<Option<Session>>,
    progress: Mutex<Arc<Progress>>,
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
            let sub = format!("{}\\{}", path.trim_end_matches('\\'), tree.name(c));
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

fn wide_text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|&c| c == 0).next().unwrap_or_default())
}

fn space(root: &str) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0, 0);
    // SAFETY: both targets are valid for the whole call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((total, free))
}

#[tauri::command(async)]
fn drives() -> Vec<Drive> {
    // SAFETY: simple queries; the label buffer outlives its call.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let name = HSTRING::from(&root);
            // 2 = removable, 3 = fixed
            if !matches!(unsafe { GetDriveTypeW(&name) }, 2 | 3) {
                return None;
            }
            let (total, free) = space(&root)?;
            let mut label = [0u16; 261];
            let _ = unsafe { GetVolumeInformationW(&name, Some(&mut label), None, None, None, None) };
            Some(Drive { root, label: wide_text(&label), total, free })
        })
        .collect()
}

#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    // Belongs to the app window, so it can't end up behind it
    rfd::AsyncFileDialog::new().set_parent(&window).pick_folder().await.map(|f| f.path().to_string_lossy().into_owned())
}

/// Resolves to false when the scan was cancelled.
#[tauri::command]
async fn scan(app: State<'_, App>, root: String, progress: Channel<(u64, u64)>) -> Reply<bool> {
    let state = Arc::new(Progress::default());
    {
        let mut current = app.progress.lock().unwrap_or_else(|e| e.into_inner());
        current.cancel.store(true, Relaxed);
        *current = state.clone();
    }
    // The old tree goes first, so two never sit in memory together
    *app.session() = None;
    let folder = root.clone();
    let job = tauri::async_runtime::spawn_blocking(move || {
        let shared = state.clone();
        let scan = std::thread::spawn(move || scanner::scan(&folder, &shared));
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
    let capacity = if root.len() <= 3 { space(&root).map_or(0, |s| s.0) } else { 0 };
    let time = history::now();
    let history = History::of(&root, tree.fast);
    // Nobody has to wait for the disk
    if let Some(history) = history.clone() {
        std::thread::spawn(move || history.save(time, &snapshot));
    }
    *app.session() = Some(Session { tree, capacity, undo: Vec::new(), history, time });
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
        Some("belongs to Windows and stays")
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
        match refusal(id, &path, s.tree.size(id), *room) {
            Some(why) => out.failed.push((s.tree.name(id).into(), why.into())),
            None => {
                *room -= s.tree.size(id);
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
                out.freed += s.tree.size(id);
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

/// How many things are in the Recycle Bin, and their size.
#[tauri::command(async)]
fn bin_content() -> (u64, u64) {
    bin::content()
}

/// Deletes what is in the Recycle Bin for good. Returns the bytes freed.
#[tauri::command(async)]
fn empty_bin(app: State<App>) -> Reply<u64> {
    let freed = bin::empty()?;
    if let Some(s) = app.session().as_mut() {
        s.undo.clear();
        forget_emptied(&mut s.tree);
    }
    Ok(freed)
}

/// Takes what is no longer in the Recycle Bin out of a scanned drive.
fn forget_emptied(tree: &mut Tree) {
    let Some(bin) = tree.children(0).find(|&c| tree.name(c).eq_ignore_ascii_case("$recycle.bin")) else { return };
    // Every account has a folder of its own in there
    let inside: Vec<u32> = tree.children(bin).flat_map(|account| tree.children(account)).collect();
    for id in inside {
        if std::fs::symlink_metadata(tree.path(id)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            tree.remove(id);
        }
    }
}

#[tauri::command(async)]
fn reveal(app: State<App>, id: u32) -> Reply<()> {
    let path = app.read(|s| s.tree.contains(id).then(|| s.tree.path(id)))?.ok_or("Not found.")?;
    use std::os::windows::process::CommandExt;
    // Explorer reads this argument in its own way, so it is passed untouched.
    // A quote can't be part of a Windows path.
    std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map(|_| ()).map_err(|e| e.to_string())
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

#[tauri::command]
fn is_admin() -> bool {
    // SAFETY: no arguments, only reads the current process token.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Opens a second copy with administrator rights. False when the user said no.
fn open_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    // SAFETY: all strings are zero-terminated and outlive the call.
    let opened = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // Values up to 32 mean it failed or the user said no
    opened.0 as usize > 32
}

#[tauri::command(async)]
fn restart_as_admin(handle: AppHandle) {
    if open_as_admin() {
        handle.exit(0);
    }
}

/// Whether this account can become administrator by just clicking Yes. For others
/// Windows asks for someone else's password, and the app would run as that person.
fn can_become_admin() -> bool {
    let (mut token, mut kind, mut got) = (HANDLE::default(), TOKEN_ELEVATION_TYPE::default(), 0);
    // SAFETY: the sizes match the variables written to, and the token is closed.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let read = GetTokenInformation(token, TokenElevationType, Some((&raw mut kind).cast()), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut got);
        let _ = CloseHandle(token);
        read.is_ok() && kind == TokenElevationTypeLimited
    }
}

fn main() {
    // The fast scan needs administrator rights, so that is asked before anything
    // opens. With a no it goes on without. `--no-admin` skips the question.
    let ask = !cfg!(debug_assertions) && !std::env::args().any(|a| a == "--no-admin");
    if ask && !is_admin() && can_become_admin() && open_as_admin() {
        return;
    }

    // The admin copy starts while the normal one is still closing, and WebView2
    // can't share its files between the two, so it gets a folder of its own
    if is_admin() && std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let folder = std::path::Path::new(&local).join("app.blackdisk.desktop").join("admin");
            // SAFETY: nothing else runs yet
            unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", folder) };
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![drives, pick_folder, scan, cancel_scan, view, children, largest_files, kinds, growth, recycle, undo, bin_content, empty_bin, reveal, find_update, install_update, is_admin, restart_as_admin])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}

#[cfg(test)]
mod tests {
    use super::{kind_of, refusal};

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
        super::forget_emptied(&mut tree);
        assert_eq!((tree.size(0), tree.files(0)), (whole, 3), "everything is still there");
        std::fs::remove_dir_all(mine.join("$RA")).unwrap();
        super::forget_emptied(&mut tree);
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
