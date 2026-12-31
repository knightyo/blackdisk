//! Moves things to the Recycle Bin and back. When Windows says an item would skip the
//! bin, the operation is stopped before it starts. Only `empty` deletes for good.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use windows::Win32::Foundation::{E_ABORT, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows_core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

const IN_USE: HRESULT = HRESULT(0x8007_0020_u32 as i32);
const DENIED: HRESULT = HRESULT(0x8007_0005_u32 as i32);
const NOT_FOUND: HRESULT = HRESULT(0x8007_0002_u32 as i32);

#[derive(Default)]
struct Seen {
    skips_bin: bool,
    /// Where the item ended up inside the Recycle Bin
    landed: Option<String>,
    failed: Option<HRESULT>,
}

#[implement(IFileOperationProgressSink)]
struct Sink(Rc<RefCell<Seen>>);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.borrow_mut().skips_bin = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, result: HRESULT, created: Ref<IShellItem>) -> Result<()> {
        let mut seen = self.0.borrow_mut();
        if result.is_err() {
            seen.failed = Some(result);
        }
        if let Some(item) = created.as_ref() {
            // SAFETY: the returned string is ours to read and free.
            unsafe {
                if let Ok(path) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    seen.landed = path.to_string().ok();
                    CoTaskMemFree(Some(path.0.cast()));
                }
            }
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// The shell wants its own single-threaded apartment. `None` when it can't have one.
fn in_shell<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::spawn(move || {
        // SAFETY: paired with CoUninitialize below on the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().ok()?;
        let done = f();
        unsafe { CoUninitialize() };
        Some(done)
    })
    .join()
    .ok()
    .flatten()
}

/// Moves each path to the Recycle Bin. For every path: where it landed, or why not.
pub fn recycle(paths: Vec<String>) -> Vec<std::result::Result<String, &'static str>> {
    let count = paths.len();
    in_shell(move || paths.iter().map(|p| recycle_one(p)).collect()).unwrap_or_else(|| vec![Err("could not be moved, Windows did not respond"); count])
}

/// Only a Mac keeps apps out of it.
pub fn is_closed() -> bool {
    false
}

/// How many things are in the Recycle Bins of all drives, and their size.
pub fn content() -> (u64, u64) {
    ask(PCWSTR::null())
}

/// Bytes in the Recycle Bin of the drive a path is on.
pub fn bytes_on(path: &str) -> u64 {
    let path = windows_core::HSTRING::from(path);
    ask(PCWSTR(path.as_ptr())).1
}

fn ask(place: PCWSTR) -> (u64, u64) {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: the struct carries its own size, and it and the text outlive the call.
    match unsafe { SHQueryRecycleBinW(place, &mut info) } {
        Ok(()) => (info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64),
        Err(_) => (0, 0),
    }
}

/// Deletes what is in the Recycle Bins of all drives for good. Returns the bytes freed.
pub fn empty() -> std::result::Result<u64, &'static str> {
    let (count, before) = content();
    if count == 0 {
        return Ok(0); // Windows calls this an error
    }
    // SAFETY: no pointers; the UI has asked already.
    let _ = in_shell(|| unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) });
    // What is left says more than the reply: a file in use stays without an error
    let (left, after) = content();
    if left >= count { Err("The Recycle Bin could not be emptied.") } else { Ok(before.saturating_sub(after)) }
}

fn recycle_one(path: &str) -> std::result::Result<String, &'static str> {
    let seen = Rc::new(RefCell::new(Seen::default()));
    let run = || -> Result<()> {
        // SAFETY: plain COM calls on this thread; every pointer lives through the call.
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOFX_EARLYFAILURE | FOFX_RECYCLEONDELETE)?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let sink: IFileOperationProgressSink = Sink(seen.clone()).into();
            op.DeleteItem(&item, &sink)?;
            op.PerformOperations()
        }
    };
    let result = run();
    let seen = seen.borrow();
    if let Some(landed) = &seen.landed {
        return Ok(landed.clone());
    }
    if seen.skips_bin {
        return Err("doesn't fit in the Recycle Bin");
    }
    Err(match seen.failed.or(result.err().map(|e| e.code())) {
        Some(IN_USE) => "is in use by another program",
        Some(DENIED) => "needs administrator rights",
        Some(NOT_FOUND) => "is already gone",
        // The shell reports most blocked deletes with its own codes
        _ => "is in use or needs administrator rights",
    })
}

/// Puts an item back where it was.
pub fn put_back(landed: &str, original: &str) -> std::result::Result<(), &'static str> {
    if Path::new(original).exists() {
        return Err("something with that name is there again");
    }
    // Inside the bin the contents are `$Rxxxx` and the note about them is `$Ixxxx`
    std::fs::rename(landed, original).map_err(|_| "is no longer in the Recycle Bin")?;
    if let Some((folder, file)) = landed.rsplit_once('\\')
        && let Some(rest) = file.strip_prefix("$R")
    {
        let _ = std::fs::remove_file(format!("{folder}\\$I{rest}"));
    }
    Ok(())
}

/// How much the Recycle Bin of this drive may hold, in bytes, if Windows says so.
/// Going over it would push older things out for good.
pub fn capacity(path: &str) -> Option<u64> {
    let mut volume = [0u16; 64];
    let drive = HSTRING::from(format!("{}\\", path.get(..2)?));
    // SAFETY: both strings are zero-terminated and the buffers outlive the calls.
    unsafe {
        GetVolumeNameForVolumeMountPointW(&drive, &mut volume).ok()?;
        // `\\?\Volume{guid}\` -> `{guid}`
        let name = String::from_utf16_lossy(&volume);
        let guid = &name[name.find('{')?..=name.find('}')?];
        let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"));
        let read = |value: &str| {
            let (mut data, mut size) = (0u32, 4u32);
            let found = RegGetValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some((&raw mut data).cast()), Some(&mut size));
            (found == ERROR_SUCCESS).then_some(data)
        };
        if read("NukeOnDelete") == Some(1) {
            return Some(0);
        }
        read("MaxCapacity").map(|mb| mb as u64 * 1024 * 1024)
    }
}

/// The folders of the Recycle Bin that are part of a scan: every account has its own.
pub fn places(tree: &scanner::Tree) -> Vec<u32> {
    let Some(bin) = tree.children(0).find(|&c| tree.name(c).eq_ignore_ascii_case("$recycle.bin")) else { return Vec::new() };
    tree.children(bin).collect()
}

#[cfg(test)]
mod tests {
    /// Deletes for good, so it only runs when asked for, and only on its own file:
    /// cargo test empties -- --ignored
    #[test]
    #[ignore = "empties the Recycle Bin"]
    fn empties_the_bin() {
        assert_eq!(super::content(), (0, 0), "there are things in the Recycle Bin, so this test won't touch it");
        let path = std::env::temp_dir().join(format!("blackdisk-empty-test-{}.bin", std::process::id()));
        std::fs::write(&path, vec![1; 3 << 20]).unwrap();
        let landed = super::recycle(vec![path.to_str().unwrap().to_string()]).remove(0).unwrap();
        let (count, bytes) = super::content();
        assert_eq!(count, 1, "something else came in");
        assert!((3 << 20..4 << 20).contains(&bytes));
        assert_eq!(super::empty(), Ok(bytes));
        assert!(!std::path::Path::new(&landed).exists() && super::content() == (0, 0));
        assert_eq!(super::empty(), Ok(0));
    }

    #[test]
    fn goes_to_the_bin_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("blackdisk-bin-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("keep/inner")).unwrap();
        std::fs::write(dir.join("keep/inner/note.txt"), "still here").unwrap();
        let path = dir.join("keep").to_str().unwrap().to_string();
        let landed = super::recycle(vec![path.clone(), format!("{path}-missing")]);
        assert!(!std::path::Path::new(&path).exists());
        assert_eq!(landed[1], Err("is already gone"));
        let landed = landed[0].as_ref().unwrap();
        assert!(landed.to_ascii_lowercase().contains("$recycle.bin"));
        super::put_back(landed, &path).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("keep/inner/note.txt")).unwrap(), "still here");
        assert!(super::put_back(landed, &path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
