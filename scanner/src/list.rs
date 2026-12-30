//! Lists one folder with a few large reads instead of one call per file.

use crate::NAME_SURROGATE;
use std::mem::offset_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileIdBothDirectoryInfo, GetFileInformationByHandleEx, OPEN_EXISTING,
};

/// Windows names are UTF-16
pub type Unit = u16;

/// Where a scan starts.
pub struct Place {
    pub root: String,
    pub path: Vec<u16>,
}

impl Place {
    pub fn new(root: &str) -> Self {
        Self { root: root.into(), path: format!(r"\\?\{}", root.trim_end_matches('\\')).encode_utf16().collect() }
    }
}

pub fn push_name(names: &mut Vec<u8>, name: &[u16]) {
    crate::tree::push_name(names, name.iter().copied());
}

pub struct Entry<'a> {
    pub name: &'a [u16],
    /// Space taken on the disk, not the length of the file
    pub size: u64,
    pub id: i64,
    pub dir: bool,
    /// A real folder to look into
    pub enter: bool,
}

pub struct Lister {
    // u64 keeps the records aligned
    buffer: Vec<u64>,
}

impl Lister {
    pub fn new(_: &Place) -> Self {
        Self { buffer: vec![0; 64 * 1024 / 8] }
    }

    /// Returns false when the folder could not be opened.
    pub fn each(&mut self, path: &[u16], mut f: impl FnMut(Entry)) -> bool {
        let mut wide = Vec::with_capacity(path.len() + 2);
        wide.extend_from_slice(path);
        if path.last() == Some(&(b':' as u16)) {
            wide.push(b'\\' as u16);
        }
        wide.push(0);
        // SAFETY: `wide` ends in a zero and outlives the call.
        let handle = unsafe {
            CreateFileW(wide.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, null_mut())
        };
        if handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let bytes = self.buffer.len() * 8;
        // SAFETY: the buffer is `bytes` long and only read after a successful call.
        while unsafe { GetFileInformationByHandleEx(handle, FileIdBothDirectoryInfo, self.buffer.as_mut_ptr().cast(), bytes as u32) } != 0 {
            let start = self.buffer.as_ptr().cast::<u8>();
            let mut at = 0;
            loop {
                // SAFETY: Windows lays the records out back to back inside the buffer,
                // each aligned to 8 bytes, linked by NextEntryOffset.
                let (info, name) = unsafe {
                    let record = start.add(at);
                    let info = &*record.cast::<FILE_ID_BOTH_DIR_INFO>();
                    let name = record.add(offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)).cast::<u16>();
                    (info, std::slice::from_raw_parts(name, info.FileNameLength as usize / 2))
                };
                let dot = b'.' as u16;
                if name != [dot] && name != [dot, dot] {
                    let dir = info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
                    // For links Windows puts the kind of link in EaSize
                    let link = info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && info.EaSize & NAME_SURROGATE != 0;
                    f(Entry { name, size: info.AllocationSize.max(0) as u64, id: info.FileId, dir, enter: dir && !link });
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                at += info.NextEntryOffset as usize;
            }
        }
        // SAFETY: the handle is open and not used again.
        unsafe { CloseHandle(handle) };
        true
    }
}
